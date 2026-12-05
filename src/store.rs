//! Per-profile SQLite persistence of the sidebar.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, params};

use crate::model::{Folder, FolderId, Sidebar, Tab, TabId};

const SCHEMA_VERSION: i64 = 1;
const TABLES: [&str; 6] = ["tab", "pin", "folder", "folder_tab", "loose", "meta"];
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
                conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            }
            SCHEMA_VERSION => {
                let present: i64 = conn.query_row(
                    &format!(
                        "SELECT count(*) FROM sqlite_master WHERE type='table' AND name IN ({})",
                        TABLES.map(|t| format!("'{t}'")).join(",")
                    ),
                    [],
                    |r| r.get(0),
                )?;
                if present != TABLES.len() as i64 {
                    return Err(StoreError::Sqlite(rusqlite::Error::InvalidQuery));
                }
            }
            _ => return Err(StoreError::Sqlite(rusqlite::Error::InvalidQuery)),
        }
        Ok(conn)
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
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".bak");
    path.with_file_name(name)
}
