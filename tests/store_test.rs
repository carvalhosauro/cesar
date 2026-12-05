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
