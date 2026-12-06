//! Per-profile SQLite persistence of the sidebar.

use std::cell::Cell;
use std::hash::{DefaultHasher, Hash, Hasher};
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
    /// Hash of the session as last written or loaded: an equal session is not rewritten.
    saved: Cell<Option<u64>>,
    /// Visits waiting for `flush_visits` (also run when the store is dropped).
    visits: Vec<(String, String, i64)>,
}

/// One history visit: url, title, unix seconds.
pub type Visit = (String, String, i64);

/// Everything `save` writes, hashed.
fn session_hash(s: &Sidebar) -> u64 {
    let mut h = DefaultHasher::new();
    for id in s.visual_order() {
        if let Some(t) = s.tab(id) {
            (t.id.0, &t.url, &t.title).hash(&mut h);
        }
    }
    s.pins().iter().map(|id| id.0).collect::<Vec<_>>().hash(&mut h);
    for f in s.folders() {
        (
            f.id.0,
            &f.name,
            f.open,
            f.tabs.iter().map(|id| id.0).collect::<Vec<_>>(),
        )
            .hash(&mut h);
    }
    s.loose().iter().map(|id| id.0).collect::<Vec<_>>().hash(&mut h);
    s.active().map(|id| id.0).hash(&mut h);
    h.finish()
}

/// Inserts a visit, or updates the latest one when it is the same URL within 30 minutes.
fn insert_visit(conn: &Connection, url: &str, title: &str, at: i64) -> Result<(), StoreError> {
    let last: Option<(i64, String, i64)> = conn
        .query_row(
            "SELECT id, url, visited_at FROM history ORDER BY visited_at DESC, id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    match last {
        Some((id, last_url, last_at)) if last_url == url && at - last_at < VISIT_COLLAPSE_SECS => {
            conn.execute(
                "UPDATE history SET title = ?1, visited_at = ?2, search_text = ?3 WHERE id = ?4",
                params![title, at, search_text(url, title), id],
            )?;
        }
        _ => {
            conn.execute(
                "INSERT INTO history(url, title, visited_at, search_text) VALUES (?1, ?2, ?3, ?4)",
                params![url, title, at, search_text(url, title)],
            )?;
        }
    }
    Ok(())
}

impl Drop for Store {
    fn drop(&mut self) {
        // Closing the app must not lose the visits still queued; nowhere to report errors.
        let _ = self.flush_visits();
    }
}

impl Store {
    /// Opens (or creates) the database. An unreadable file, a future schema version
    /// or a missing table moves the file to `<name>.bak` and starts a fresh database.
    pub fn open(path: &Path) -> Result<Store, StoreError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match Self::open_existing(path) {
            Ok(conn) => Ok(Store::with(conn)),
            // Locked by another process: a healthy file, not one to move aside.
            Err(e) if is_busy(&e) => Err(e),
            Err(_) => {
                move_aside(path)?;
                let conn = Self::open_existing(path)?;
                Ok(Store::with(conn))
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
                move_aside(path)?;
                let fresh = Self::open(path)?;
                Ok((fresh, Sidebar::new()))
            }
        }
    }

    fn with(conn: Connection) -> Store {
        Store {
            conn,
            saved: Cell::new(None),
            visits: Vec::new(),
        }
    }

    fn open_existing(path: &Path) -> Result<Connection, StoreError> {
        let conn = Connection::open(path)?;
        // WAL + NORMAL: a commit appends to the log without an fsync of the main file;
        // on btrfs that took a save from ~12 ms to well under 1 ms. A power cut can lose
        // the last commit, never corrupt the file.
        // Best effort: a filesystem without shared memory (some NFS homes) refuses WAL,
        // and the default journal still works. Corruption shows up in the checks below.
        let mode: String = conn
            .pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))
            .or_else(|e| if sqlite_busy(&e) { Err(e) } else { Ok(String::new()) })?;
        if mode.eq_ignore_ascii_case("wal") {
            conn.pragma_update(None, "synchronous", "NORMAL")?;
        }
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
        self.add_visits(&[(url.to_string(), title.to_string(), at)])
    }

    /// Records several visits in one transaction, in order (same rule as `add_visit`).
    pub fn add_visits(&mut self, visits: &[Visit]) -> Result<(), StoreError> {
        let tx = self.conn.transaction()?;
        for (url, title, at) in visits {
            insert_visit(&tx, url, title, *at)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Queues a visit in memory; `flush_visits` (or dropping the store) writes the queue.
    pub fn queue_visit(&mut self, url: &str, title: &str, at: i64) {
        self.visits.push((url.to_string(), title.to_string(), at));
    }

    pub fn has_queued_visits(&self) -> bool {
        !self.visits.is_empty()
    }

    /// Writes the queued visits in one transaction; returns how many. On error they stay
    /// queued for the next try.
    pub fn flush_visits(&mut self) -> Result<usize, StoreError> {
        if self.visits.is_empty() {
            return Ok(0);
        }
        let queued = std::mem::take(&mut self.visits);
        match self.add_visits(&queued) {
            Ok(()) => Ok(queued.len()),
            Err(e) => {
                self.visits = queued;
                Err(e)
            }
        }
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

    /// Distinct URLs whose URL or title contains `query`, newest first (queued visits
    /// included: they are written first).
    pub fn search_history(&mut self, query: &str, limit: usize) -> Result<Vec<HistoryEntry>, StoreError> {
        self.flush_visits()?;
        let pattern = format!("%{}%", fold(query).replace('%', "\\%").replace('_', "\\_"));
        self.history_query(
            "SELECT url, title, MAX(visited_at) AS at FROM history
             WHERE search_text LIKE ?1 ESCAPE '\\'
             GROUP BY url ORDER BY at DESC LIMIT ?2",
            &[&pattern, &(limit as i64)],
        )
    }

    /// Latest visits (one per URL), newest first (queued visits included).
    pub fn recent_history(&mut self, limit: usize) -> Result<Vec<HistoryEntry>, StoreError> {
        self.flush_visits()?;
        self.history_query(
            "SELECT url, title, MAX(visited_at) AS at FROM history GROUP BY url ORDER BY at DESC LIMIT ?1",
            &[&(limit as i64)],
        )
    }

    /// Deletes visits at or after `since` (unix seconds), or everything with `None`.
    /// Queued visits in that range are dropped too, so they can't come back on the next flush.
    pub fn clear_history(&mut self, since: Option<i64>) -> Result<(), StoreError> {
        self.visits.retain(|(_, _, at)| since.is_some_and(|t| *at < t));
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

    /// Replaces everything stored with the given sidebar, in one transaction. Returns
    /// `false` without touching the disk when the session equals the last one written or
    /// loaded.
    pub fn save(&mut self, s: &Sidebar) -> Result<bool, StoreError> {
        let hash = session_hash(s);
        if self.saved.get() == Some(hash) {
            return Ok(false);
        }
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
        self.saved.set(Some(hash));
        Ok(true)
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
        let sidebar = Sidebar::from_parts(tabs, pins, folders, loose, active);
        self.saved.set(Some(session_hash(&sidebar)));
        Ok(sidebar)
    }
}

fn sqlite_busy(e: &rusqlite::Error) -> bool {
    matches!(
        e,
        rusqlite::Error::SqliteFailure(f, _)
            if matches!(f.code, rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

fn is_busy(e: &StoreError) -> bool {
    matches!(e, StoreError::Sqlite(e) if sqlite_busy(e))
}

/// Renames the database to `<name>.bak`, and its WAL and shared-memory files with it, so
/// an old log is never replayed onto the fresh file.
fn move_aside(path: &Path) -> Result<(), StoreError> {
    std::fs::rename(path, backup_path(path))?;
    for suffix in ["-wal", "-shm"] {
        let mut side = path.as_os_str().to_os_string();
        side.push(suffix);
        let side = PathBuf::from(side);
        if side.exists() {
            std::fs::rename(&side, backup_path(&side))?;
        }
    }
    Ok(())
}

fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().map_or_default(std::ffi::OsStr::to_os_string);
    name.push(".bak");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_aside_takes_the_wal_and_shm_along() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("cesar.db");
        for (name, body) in [("cesar.db", "db"), ("cesar.db-wal", "wal"), ("cesar.db-shm", "shm")] {
            std::fs::write(dir.path().join(name), body).unwrap();
        }
        move_aside(&db).unwrap();
        for (name, body) in [
            ("cesar.db.bak", "db"),
            ("cesar.db-wal.bak", "wal"),
            ("cesar.db-shm.bak", "shm"),
        ] {
            assert_eq!(std::fs::read_to_string(dir.path().join(name)).unwrap(), body);
        }
        assert!(!dir.path().join("cesar.db-wal").exists());
    }
}
