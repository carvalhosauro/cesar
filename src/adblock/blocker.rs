//! Keeps the compiled content-blocker filter up to date: loads the last compiled filter at
//! startup, re-downloads EasyList/EasyPrivacy once a day, converts and recompiles them.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gtk::{gio, glib};
use soup::prelude::*;

use super::convert::to_json;
use super::lists::{MAX_RULES, SOURCES, cap_rules, needs_refresh, rules_from_lists};

const FILTER_ID: &str = "cesar-easylist";

/// Starts the blocker. `on_filter` runs with the compiled filter each time one is ready
/// (first the cached one, then a refreshed one if the lists were updated).
pub fn start(store_dir: &Path, cache_dir: &Path, on_filter: impl Fn(webkit6::UserContentFilter) + 'static) {
    let _ = std::fs::create_dir_all(store_dir);
    let _ = std::fs::create_dir_all(cache_dir);
    let store = webkit6::UserContentFilterStore::new(&store_dir.to_string_lossy());
    let cache_dir = cache_dir.to_path_buf();
    glib::spawn_future_local(async move {
        let cached = store.load_future(FILTER_ID).await.ok();
        let had_filter = cached.is_some();
        if let Some(filter) = cached {
            on_filter(filter);
        }
        let downloaded = refresh_lists(&cache_dir).await;
        if !downloaded && had_filter {
            return;
        }
        let Some(json) = convert_cached(cache_dir).await else {
            return;
        };
        match store
            .save_future(FILTER_ID, &glib::Bytes::from_owned(json.into_bytes()))
            .await
        {
            Ok(filter) => on_filter(filter),
            Err(e) => glib::g_warning!("cesar", "content blocker compile failed: {e}"),
        }
    });
}

/// Downloads stale lists. Returns true if at least one list was updated.
async fn refresh_lists(cache_dir: &Path) -> bool {
    let session = soup::Session::new();
    let mut updated = false;
    for (name, url) in SOURCES {
        let path = cache_dir.join(name);
        if !needs_refresh(&path, SystemTime::now()) {
            continue;
        }
        let Ok(msg) = soup::Message::new("GET", url) else {
            continue;
        };
        match session.send_and_read_future(&msg, glib::Priority::LOW).await {
            Ok(bytes) if msg.status() == soup::Status::Ok && !bytes.is_empty() => {
                if std::fs::write(&path, &bytes[..]).is_ok() {
                    updated = true;
                }
            }
            Ok(_) => glib::g_warning!("cesar", "filter list {url}: HTTP {:?}", msg.status()),
            Err(e) => glib::g_warning!("cesar", "filter list {url}: {e}"),
        }
    }
    updated
}

/// Converts the cached lists off the main thread. `None` when no list is cached.
async fn convert_cached(cache_dir: PathBuf) -> Option<String> {
    gio::spawn_blocking(move || {
        let texts: Vec<String> = SOURCES
            .iter()
            .filter_map(|(name, _)| std::fs::read_to_string(cache_dir.join(name)).ok())
            .collect();
        if texts.is_empty() {
            return None;
        }
        let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
        Some(to_json(&cap_rules(rules_from_lists(&refs), MAX_RULES)))
    })
    .await
    .ok()
    .flatten()
}
