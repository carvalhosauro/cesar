use cesar::model::Sidebar;
use cesar::store::Store;
use tempfile::tempdir;

#[test]
fn roundtrip_preserves_everything() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("p/cesar.db");
    let mut s = Sidebar::new();
    let f = s.add_folder("Referências");
    let a = s.new_tab("https://a.com");
    s.set_title(a, "A");
    s.pin(a);
    let b = s.new_tab("https://b.com");
    s.move_to_folder(b, f);
    s.toggle_folder(f);
    let c = s.new_tab("https://c.com");
    let mut st = Store::open(&path).unwrap();
    st.save(&s).unwrap();
    let l = Store::open(&path).unwrap().load().unwrap();
    assert_eq!(l.pins(), s.pins());
    assert_eq!(l.folders(), s.folders());
    assert_eq!(l.loose(), s.loose());
    assert_eq!(l.active(), Some(c));
    assert_eq!(l.tab(a).unwrap().title, "A");
}

#[test]
fn missing_db_loads_empty() {
    let dir = tempdir().unwrap();
    let l = Store::open(&dir.path().join("cesar.db")).unwrap().load().unwrap();
    assert!(l.visual_order().is_empty());
    assert_eq!(l.active(), None);
}

#[test]
fn corrupt_db_is_backed_up_and_replaced() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cesar.db");
    std::fs::write(&path, b"isto nao e sqlite").unwrap();
    let l = Store::open(&path).unwrap().load().unwrap();
    assert!(l.visual_order().is_empty());
    assert_eq!(
        std::fs::read(dir.path().join("cesar.db.bak")).unwrap(),
        b"isto nao e sqlite"
    );
}

#[test]
fn future_schema_version_is_backed_up() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cesar.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .pragma_update(None, "user_version", 99)
        .unwrap();
    Store::open(&path).unwrap();
    assert!(dir.path().join("cesar.db.bak").exists());
}

#[test]
fn db_that_fails_to_load_is_backed_up_and_starts_empty() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cesar.db");
    Store::open(&path).unwrap();
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute(
            "INSERT INTO folder(id, name, open, ord) VALUES (1, NULL, 'not-a-bool', 0)",
            [],
        )
        .unwrap();
    }
    let (_store, sidebar) = Store::open_and_load(&path).unwrap();
    assert!(sidebar.visual_order().is_empty());
    assert!(sidebar.folders().is_empty());
    assert!(dir.path().join("cesar.db.bak").exists());
}

#[test]
fn open_and_load_returns_saved_session() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cesar.db");
    let mut s = Sidebar::new();
    let a = s.new_tab("https://a.com");
    Store::open(&path).unwrap().save(&s).unwrap();
    let (_store, l) = Store::open_and_load(&path).unwrap();
    assert_eq!(l.loose(), &[a]);
    assert!(!dir.path().join("cesar.db.bak").exists());
}

// ---- Plan 2: history and per-site zoom (schema v2) ----

use cesar::store::HistoryEntry;

fn fresh() -> (tempfile::TempDir, Store) {
    let dir = tempdir().unwrap();
    let st = Store::open(&dir.path().join("cesar.db")).unwrap();
    (dir, st)
}

#[test]
fn add_visit_collapses_repeat_within_30_min() {
    let (_d, mut st) = fresh();
    st.add_visit("https://a.com/", "A", 1000).unwrap();
    st.add_visit("https://a.com/", "A2", 1000 + 60).unwrap();
    let h = st.recent_history(10).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].title, "A2");
    // After 30 minutes a new visit is recorded; the list still shows one row per URL,
    // now with the latest visit.
    st.add_visit("https://a.com/", "A3", 1000 + 60 + 31 * 60).unwrap();
    let h = st.recent_history(10).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].title, "A3");
    assert_eq!(h[0].visited_at, 1000 + 60 + 31 * 60);
}

#[test]
fn search_history_matches_title_and_url_newest_first() {
    let (_d, mut st) = fresh();
    st.add_visit("https://github.com/x", "Repo", 10).unwrap();
    st.add_visit("https://rust-lang.org/", "Rust GitHub mirror", 20)
        .unwrap();
    st.add_visit("https://other.com/", "Other", 30).unwrap();
    let h: Vec<HistoryEntry> = st.search_history("github", 10).unwrap();
    assert_eq!(
        h.iter().map(|e| e.url.as_str()).collect::<Vec<_>>(),
        vec!["https://rust-lang.org/", "https://github.com/x"]
    );
}

#[test]
fn search_history_is_limited() {
    let (_d, mut st) = fresh();
    for i in 0..2000 {
        st.add_visit(&format!("https://site{i}.com/"), "Site", i).unwrap();
    }
    assert_eq!(st.search_history("site", 5).unwrap().len(), 5);
    assert_eq!(st.recent_history(5).unwrap().len(), 5);
}

#[test]
fn clear_history_since_keeps_older() {
    let (_d, mut st) = fresh();
    st.add_visit("https://old.com/", "Old", 100).unwrap();
    st.add_visit("https://new.com/", "New", 5000).unwrap();
    st.clear_history(Some(1000)).unwrap();
    let h = st.recent_history(10).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].url, "https://old.com/");
    st.clear_history(None).unwrap();
    assert!(st.recent_history(10).unwrap().is_empty());
}

#[test]
fn zoom_roundtrip_and_reset() {
    let (_d, mut st) = fresh();
    assert_eq!(st.zoom_for("medium.com").unwrap(), None);
    st.set_zoom("medium.com", 0.8).unwrap();
    assert_eq!(st.zoom_for("medium.com").unwrap(), Some(0.8));
    st.set_zoom("medium.com", 1.0).unwrap();
    assert_eq!(st.zoom_for("medium.com").unwrap(), None);
}

#[test]
fn v1_database_migrates_to_v2() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cesar.db");
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE tab(id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL);
             CREATE TABLE pin(tab_id INTEGER, ord INTEGER);
             CREATE TABLE folder(id INTEGER PRIMARY KEY, name TEXT, open INTEGER, ord INTEGER);
             CREATE TABLE folder_tab(folder_id INTEGER, tab_id INTEGER, ord INTEGER);
             CREATE TABLE loose(tab_id INTEGER, ord INTEGER);
             CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);
             INSERT INTO tab VALUES (1, 'https://a.com', 'A');
             INSERT INTO loose VALUES (1, 0);
             PRAGMA user_version = 1;",
        )
        .unwrap();
    }
    let mut st = Store::open(&path).unwrap();
    assert_eq!(st.load().unwrap().loose().len(), 1);
    st.add_visit("https://a.com", "A", 1).unwrap();
    assert!(!dir.path().join("cesar.db.bak").exists());
}

#[test]
fn save_does_not_erase_history() {
    let (_d, mut st) = fresh();
    st.add_visit("https://a.com/", "A", 1).unwrap();
    st.save(&Sidebar::new()).unwrap();
    assert_eq!(st.recent_history(10).unwrap().len(), 1);
}

#[test]
fn search_history_ignores_accents_and_case() {
    let (_d, mut st) = fresh();
    st.add_visit("https://h.com/", "École Française", 1).unwrap();
    st.add_visit("https://m.com/", "Escola de Música", 2).unwrap();
    assert_eq!(st.search_history("ecole", 5).unwrap().len(), 1);
    assert_eq!(st.search_history("ÉCOLE", 5).unwrap().len(), 1);
    assert_eq!(st.search_history("musica", 5).unwrap()[0].url, "https://m.com/");
}

#[test]
fn v2_history_is_searchable_without_accents_after_upgrade() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cesar.db");
    {
        let c = rusqlite::Connection::open(&path).unwrap();
        c.execute_batch(
            "CREATE TABLE tab(id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL);
             CREATE TABLE pin(tab_id INTEGER, ord INTEGER);
             CREATE TABLE folder(id INTEGER PRIMARY KEY, name TEXT, open INTEGER, ord INTEGER);
             CREATE TABLE folder_tab(folder_id INTEGER, tab_id INTEGER, ord INTEGER);
             CREATE TABLE loose(tab_id INTEGER, ord INTEGER);
             CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT);
             CREATE TABLE history(id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL, visited_at INTEGER NOT NULL);
             CREATE TABLE zoom(site TEXT PRIMARY KEY, level REAL NOT NULL);
             INSERT INTO history(url, title, visited_at) VALUES ('https://m.com/', 'Música', 1);
             PRAGMA user_version = 2;",
        )
        .unwrap();
    }
    let mut st = Store::open(&path).unwrap();
    assert_eq!(st.search_history("musica", 5).unwrap().len(), 1);
    assert!(!dir.path().join("cesar.db.bak").exists());
}

// ---- Plan 5: cheap, skipped and batched writes ----

/// Changes when another connection commits (compare values read on the same `watcher`).
fn data_version(watcher: &rusqlite::Connection) -> i64 {
    watcher.pragma_query_value(None, "data_version", |r| r.get(0)).unwrap()
}

#[test]
fn wal_mode_is_on() {
    let (dir, _st) = fresh();
    let mode: String = rusqlite::Connection::open(dir.path().join("cesar.db"))
        .unwrap()
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
}

#[test]
fn unchanged_session_is_not_written() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cesar.db");
    let mut s = Sidebar::new();
    s.new_tab("https://a.com");
    let mut st = Store::open(&path).unwrap();
    assert!(st.save(&s).unwrap());
    // A second connection sees data_version change only when someone else commits.
    let watcher = rusqlite::Connection::open(&path).unwrap();
    let before = data_version(&watcher);
    assert!(!st.save(&s).unwrap());
    assert_eq!(data_version(&watcher), before);
}

#[test]
fn loaded_session_saved_unchanged_is_skipped() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cesar.db");
    let mut s = Sidebar::new();
    s.new_tab("https://a.com");
    Store::open(&path).unwrap().save(&s).unwrap();
    let (mut st, loaded) = Store::open_and_load(&path).unwrap();
    assert!(!st.save(&loaded).unwrap());
}

#[test]
fn any_change_is_written() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cesar.db");
    let mut s = Sidebar::new();
    let a = s.new_tab("https://a.com");
    let mut st = Store::open(&path).unwrap();
    st.save(&s).unwrap();
    let watcher = rusqlite::Connection::open(&path).unwrap();
    let v = data_version(&watcher);
    s.set_title(a, "Novo título");
    assert!(st.save(&s).unwrap());
    assert_ne!(data_version(&watcher), v);
    assert_eq!(
        Store::open(&path).unwrap().load().unwrap().tab(a).unwrap().title,
        "Novo título"
    );
    // Moving a tab (same titles and URLs) is a change too.
    let b = s.new_tab("https://b.com");
    st.save(&s).unwrap();
    s.pin(b);
    assert!(st.save(&s).unwrap());
}

#[test]
fn add_visits_collapses_like_add_visit() {
    let (_d, mut st) = fresh();
    st.add_visits(&[
        ("https://a.com/".into(), "A".into(), 1000),
        ("https://a.com/".into(), "A2".into(), 1060),
        ("https://b.com/".into(), "B".into(), 1100),
    ])
    .unwrap();
    let h = st.recent_history(10).unwrap();
    assert_eq!(h.len(), 2);
    assert_eq!((h[0].title.as_str(), h[1].title.as_str()), ("B", "A2"));
}

#[test]
fn queued_visits_are_written_on_flush() {
    let (d, mut st) = fresh();
    let rows = || -> i64 {
        rusqlite::Connection::open(d.path().join("cesar.db"))
            .unwrap()
            .query_row("SELECT count(*) FROM history", [], |r| r.get(0))
            .unwrap()
    };
    st.queue_visit("https://a.com/", "A", 1000);
    st.queue_visit("https://b.com/", "B", 1001);
    assert_eq!(rows(), 0);
    assert_eq!(st.flush_visits().unwrap(), 2);
    assert_eq!(rows(), 2);
    assert_eq!(st.flush_visits().unwrap(), 0);
}

#[test]
fn queued_visits_survive_close() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cesar.db");
    let mut st = Store::open(&path).unwrap();
    st.queue_visit("https://a.com/", "A", 1000);
    drop(st);
    let h = Store::open(&path).unwrap().recent_history(10).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].url, "https://a.com/");
}

#[test]
fn queued_visits_show_in_history_and_search() {
    let (_d, mut st) = fresh();
    st.queue_visit("https://a.com/", "Alfa", 1000);
    assert_eq!(st.recent_history(10).unwrap().len(), 1);
    st.queue_visit("https://b.com/", "Beta", 1001);
    assert_eq!(st.search_history("beta", 10).unwrap().len(), 1);
}

#[test]
fn clear_history_drops_queued_visits() {
    let (_d, mut st) = fresh();
    st.add_visit("https://old.com/", "Old", 100).unwrap();
    st.queue_visit("https://a.com/", "A", 1000);
    st.clear_history(Some(500)).unwrap();
    st.flush_visits().unwrap();
    let h = st.recent_history(10).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].url, "https://old.com/");
    st.queue_visit("https://b.com/", "B", 2000);
    st.clear_history(None).unwrap();
    assert!(st.recent_history(10).unwrap().is_empty());
}

#[test]
fn busy_database_is_an_error_not_corruption() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("cesar.db");
    let mut s = Sidebar::new();
    s.new_tab("https://a.com");
    Store::open(&path).unwrap().save(&s).unwrap();
    // A database from before WAL (rollback journal): an exclusive lock blocks readers.
    let locker = rusqlite::Connection::open(&path).unwrap();
    let _: String = locker
        .pragma_update_and_check(None, "journal_mode", "DELETE", |r| r.get(0))
        .unwrap();
    locker.execute_batch("BEGIN EXCLUSIVE").unwrap();
    assert!(Store::open(&path).is_err());
    assert!(
        !dir.path().join("cesar.db.bak").exists(),
        "a locked database was moved aside"
    );
    locker.execute_batch("COMMIT").unwrap();
    assert_eq!(Store::open(&path).unwrap().load().unwrap().loose().len(), 1);
}

fn history_rows(d: &tempfile::TempDir) -> i64 {
    rusqlite::Connection::open(d.path().join("cesar.db"))
        .unwrap()
        .query_row("SELECT count(*) FROM history", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn repeat_visit_updates_the_row_until_30_minutes_pass() {
    let (d, mut st) = fresh();
    st.add_visit("https://a.com/", "A", 1000).unwrap();
    st.add_visit("https://a.com/", "A2", 1060).unwrap();
    assert_eq!(history_rows(&d), 1);
    // Exactly 30 minutes after the last visit is a new visit.
    st.add_visit("https://a.com/", "A3", 1060 + 30 * 60).unwrap();
    assert_eq!(history_rows(&d), 2);
}

#[test]
fn has_queued_visits_until_flushed() {
    let (_d, mut st) = fresh();
    assert!(!st.has_queued_visits());
    st.queue_visit("https://a.com/", "A", 1000);
    assert!(st.has_queued_visits());
    st.flush_visits().unwrap();
    assert!(!st.has_queued_visits());
}

#[test]
fn clear_history_since_drops_queued_visits_at_that_second() {
    let (_d, mut st) = fresh();
    st.queue_visit("https://before.com/", "Before", 499);
    st.queue_visit("https://at.com/", "At", 500);
    st.clear_history(Some(500)).unwrap();
    let urls: Vec<String> = st.recent_history(10).unwrap().into_iter().map(|h| h.url).collect();
    assert_eq!(urls, ["https://before.com/"]);
}
