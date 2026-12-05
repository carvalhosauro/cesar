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
    let st = Store::open(&path).unwrap();
    assert_eq!(st.search_history("musica", 5).unwrap().len(), 1);
    assert!(!dir.path().join("cesar.db.bak").exists());
}
