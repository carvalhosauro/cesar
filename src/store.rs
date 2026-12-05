//! Per-profile SQLite persistence of the sidebar.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

use crate::model::{Folder, FolderId, Sidebar, Tab, TabId};
use crate::text::fold;

/// What history search matches against: url and title, lowercase, no accents.
fn search_text(url: &str, title: &str) -> String {
    fold(&format!("{url} {title}"))
}

const SCHEMA_VERSION: i64 = 3;
/// Session tables, rewritten on every save.
const TABLES: [&str; 6] = ["tab", "pin", "folder", "folder_tab", "loose", "meta"];
/// Tables added in schema v2; `save` never touches them.
const V2_TABLES: [&str; 2] = ["history", "zoom"];
const V2_SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL, visited_at INTEGER NOT NULL, search_text TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS history_visited ON history(visited_at);
CREATE TABLE IF NOT EXISTS zoom(site TEXT PRIMARY KEY, level REAL NOT NULL);
";
/// A repeat visit to the same URL within this window updates the last entry.
const VISIT_COLLAPSE_SECS: i64 = 30 * 60;

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    /// Unix seconds.
    pub visited_at: i64,
}
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS tab(id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pin(tab_id INTEGER, ord INTEGER);
CREATE TABLE IF NOT EXISTS folder(id INTEGER PRIMARY KEY, name TEXT, open INTEGER, ord INTEGER);
CREATE TABLE IF NOT EXISTS folder_tab(folder_id INTEGER, tab_id INTEGER, ord INTEGER);
CREATE TABLE IF NOT EXISTS loose(tab_id INTEGER, ord INTEGER);
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
";

#[derive(Debug)]
pub enum StoreError {
    Sqlite(rusqlite::Error),
    Io(std::io::Error),
}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Sqlite(e)
    }
}

impl From<std::io::Error> for StoreError {
    fn from(e: std::io::Error) -> Self {
        StoreError::Io(e)
    }
}

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (or creates) the database. An unreadable file, a future schema version
    /// or a missing table moves the file to `<name>.bak` and starts a fresh database.
    pub fn open(path: &Path) -> Result<Store, StoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match Self::open_existing(path) {
            Ok(conn) => Ok(Store { conn }),
            Err(_) => {
                std::fs::rename(path, backup_path(path))?;
                let conn = Self::open_existing(path)?;
                Ok(Store { conn })
            }
        }
    }

    /// Opens the database and loads the session. A file whose data cannot be loaded is
    /// treated like a corrupt file: moved to `<name>.bak`, replaced by a fresh database,
    /// and the session starts empty.
    pub fn open_and_load(path: &Path) -> Result<(Store, Sidebar), StoreError> {
        let store = Self::open(path)?;
        match store.load() {
            Ok(sidebar) => Ok((store, sidebar)),
            Err(_) => {
                drop(store);
                std::fs::rename(path, backup_path(path))?;
                let fresh = Self::open(path)?;
                Ok((fresh, Sidebar::new()))
            }
        }
    }

    fn open_existing(path: &Path) -> Result<Connection, StoreError> {
        let conn = Connection::open(path)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        match version {
            0 => {
                conn.execute_batch(SCHEMA)?;
                conn.execute_batch(V2_SCHEMA)?;
                conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            1 => {
                Self::require_tables(&conn, &TABLES)?;
                conn.execute_batch(V2_SCHEMA)?;
                conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            2 => {
                Self::require_tables(&conn, &TABLES)?;
                Self::require_tables(&conn, &V2_TABLES)?;
                conn.execute_batch("ALTER TABLE history ADD COLUMN search_text TEXT NOT NULL DEFAULT ''")?;
                Self::backfill_search_text(&conn)?;
                conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            SCHEMA_VERSION => {
                Self::require_tables(&conn, &TABLES)?;
                Self::require_tables(&conn, &V2_TABLES)?;
            }
            _ => return Err(StoreError::Sqlite(rusqlite::Error::InvalidQuery)),
        }
        Ok(conn)
    }

    /// Fills `search_text` (folded url + title) for rows written before schema v3.
    fn backfill_search_text(conn: &Connection) -> Result<(), StoreError> {
        let rows: Vec<(i64, String, String)> = conn
            .prepare("SELECT id, url, title FROM history")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        for (id, url, title) in rows {
            conn.execute(
                "UPDATE history SET search_text = ?1 WHERE id = ?2",
                params![search_text(&url, &title), id],
            )?;
        }
        Ok(())
    }

    fn require_tables(conn: &Connection, names: &[&str]) -> Result<(), StoreError> {
        let present: i64 = conn.query_row(
            &format!(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ({})",
                names.iter().map(|t| format!("'{t}'")).collect::<Vec<_>>().join(",")
            ),
            [],
            |r| r.get(0),
        )?;
        if present != names.len() as i64 {
            return Err(StoreError::Sqlite(rusqlite::Error::InvalidQuery));
        }
        Ok(())
    }

    /// Records a visit; a repeat of the latest URL within 30 minutes updates it instead.
    pub fn add_visit(&mut self, url: &str, title: &str, at: i64) -> Result<(), StoreError> {
        let last: Option<(i64, String, i64)> = self
            .conn
            .query_row(
                "SELECT id, url, visited_at FROM history ORDER BY visited_at DESC, id DESC LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok();
        match last {
            Some((id, last_url, last_at)) if last_url == url && at - last_at < VISIT_COLLAPSE_SECS => {
                self.conn.execute(
                    "UPDATE history SET title = ?1, visited_at = ?2, search_text = ?3 WHERE id = ?4",
                    params![title, at, search_text(url, title), id],
                )?;
            }
            _ => {
                self.conn.execute(
                    "INSERT INTO history(url, title, visited_at, search_text) VALUES (?1, ?2, ?3, ?4)",
                    params![url, title, at, search_text(url, title)],
                )?;
            }
        }
        Ok(())
    }

    fn history_query(&self, sql: &str, args: &[&dyn rusqlite::ToSql]) -> Result<Vec<HistoryEntry>, StoreError> {
        Ok(self
            .conn
            .prepare(sql)?
            .query_map(args, |r| {
                Ok(HistoryEntry {
                    url: r.get(0)?,
                    title: r.get(1)?,
                    visited_at: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?)
    }

    /// Distinct URLs whose URL or title contains `query`, newest first.
    pub fn search_history(&self, query: &str, limit: usize) -> Result<Vec<HistoryEntry>, StoreError> {
        let pattern = format!("%{}%", fold(query).replace('%', "\\%").replace('_', "\\_"));
        self.history_query(
            "SELECT url, title, MAX(visited_at) AS at FROM history
             WHERE search_text LIKE ?1 ESCAPE '\\'
             GROUP BY url ORDER BY at DESC LIMIT ?2",
            &[&pattern, &(limit as i64)],
        )
    }

    /// Latest visits (one per URL), newest first.
    pub fn recent_history(&self, limit: usize) -> Result<Vec<HistoryEntry>, StoreError> {
        self.history_query(
            "SELECT url, title, MAX(visited_at) AS at FROM history GROUP BY url ORDER BY at DESC LIMIT ?1",
            &[&(limit as i64)],
        )
    }

    /// Deletes visits at or after `since` (unix seconds), or everything with `None`.
    pub fn clear_history(&mut self, since: Option<i64>) -> Result<(), StoreError> {
        match since {
            Some(t) => self
                .conn
                .execute("DELETE FROM history WHERE visited_at >= ?1", params![t])?,
            None => self.conn.execute("DELETE FROM history", [])?,
        };
        Ok(())
    }

    pub fn zoom_for(&self, site: &str) -> Result<Option<f64>, StoreError> {
        Ok(self
            .conn
            .query_row("SELECT level FROM zoom WHERE site = ?1", params![site], |r| r.get(0))
            .ok())
    }

    /// Stores a site's zoom; 100% removes the entry.
    pub fn set_zoom(&mut self, site: &str, level: f64) -> Result<(), StoreError> {
        if (level - 1.0).abs() < 1e-9 {
            self.conn.execute("DELETE FROM zoom WHERE site = ?1", params![site])?;
        } else {
            self.conn.execute(
                "INSERT INTO zoom(site, level) VALUES (?1, ?2) ON CONFLICT(site) DO UPDATE SET level = ?2",
                params![site, level],
            )?;
        }
        Ok(())
    }

    /// Replaces everything stored with the given sidebar, in one transaction.
    pub fn save(&mut self, s: &Sidebar) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        for t in TABLES {
            tx.execute(&format!("DELETE FROM {t}"), [])?;
        }
        for id in s.visual_order() {
            if let Some(tab) = s.tab(id) {
                tx.execute(
                    "INSERT INTO tab(id, url, title) VALUES (?1, ?2, ?3)",
                    params![tab.id.0, tab.url, tab.title],
                )?;
            }
        }
        for (ord, id) in s.pins().iter().enumerate() {
            tx.execute("INSERT INTO pin(tab_id, ord) VALUES (?1, ?2)", params![id.0, ord])?;
        }
        for (ord, f) in s.folders().iter().enumerate() {
            tx.execute(
                "INSERT INTO folder(id, name, open, ord) VALUES (?1, ?2, ?3, ?4)",
                params![f.id.0, f.name, f.open, ord],
            )?;
            for (tord, id) in f.tabs.iter().enumerate() {
                tx.execute(
                    "INSERT INTO folder_tab(folder_id, tab_id, ord) VALUES (?1, ?2, ?3)",
                    params![f.id.0, id.0, tord],
                )?;
            }
        }
        for (ord, id) in s.loose().iter().enumerate() {
            tx.execute("INSERT INTO loose(tab_id, ord) VALUES (?1, ?2)", params![id.0, ord])?;
        }
        if let Some(a) = s.active() {
            tx.execute(
                "INSERT INTO meta(key, value) VALUES ('active', ?1)",
                params![a.0.to_string()],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load(&self) -> Result<Sidebar, StoreError> {
        let tabs = self
            .conn
            .prepare("SELECT id, url, title FROM tab")?
            .query_map([], |r| {
                Ok(Tab {
                    id: TabId(r.get(0)?),
                    url: r.get(1)?,
                    title: r.get(2)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let ids = |sql: &str| -> Result<Vec<TabId>, StoreError> {
            Ok(self
                .conn
                .prepare(sql)?
                .query_map([], |r| Ok(TabId(r.get(0)?)))?
                .collect::<Result<Vec<_>, _>>()?)
        };
        let pins = ids("SELECT tab_id FROM pin ORDER BY ord")?;
        let loose = ids("SELECT tab_id FROM loose ORDER BY ord")?;
        let mut folders = self
            .conn
            .prepare("SELECT id, name, open FROM folder ORDER BY ord")?
            .query_map([], |r| {
                Ok(Folder {
                    id: FolderId(r.get(0)?),
                    name: r.get(1)?,
                    open: r.get(2)?,
                    tabs: vec![],
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let mut stmt = self
            .conn
            .prepare("SELECT tab_id FROM folder_tab WHERE folder_id = ?1 ORDER BY ord")?;
        for f in &mut folders {
            f.tabs = stmt
                .query_map(params![f.id.0], |r| Ok(TabId(r.get(0)?)))?
                .collect::<Result<Vec<_>, _>>()?;
        }
        let active: Option<TabId> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'active'", [], |r| {
                r.get::<_, String>(0)
            })
            .ok()
            .and_then(|v| v.parse().ok())
            .map(TabId);
        Ok(Sidebar::from_parts(tabs, pins, folders, loose, active))
    }
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map_or_default(std::ffi::OsStr::to_os_string);
    name.push(".bak");
    path.with_file_name(name)
}
