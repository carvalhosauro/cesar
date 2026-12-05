//! `ViewFactory` backed by WebKitGTK: every WebView shares the profile's network session
//! (cookies, storage and cache live in the profile's directories).

use webkit6::prelude::*;

use crate::engine::ViewFactory;
use crate::profile::ProfilePaths;

pub struct WebKitFactory {
    session: webkit6::NetworkSession,
}

impl WebKitFactory {
    pub fn new(paths: &ProfilePaths) -> Self {
        for dir in [&paths.data, &paths.cache] {
            if let Err(e) = std::fs::create_dir_all(dir) {
                gtk::glib::g_warning!("cesar", "cannot create {}: {e}", dir.display());
            }
        }
        let session = webkit6::NetworkSession::new(paths.data.to_str(), paths.cache.to_str());
        if let Some(manager) = session.website_data_manager() {
            manager.set_favicons_enabled(true);
        }
        WebKitFactory { session }
    }

    /// Favicons of pages visited with this profile (also for tabs not loaded yet).
    pub fn favicon_database(&self) -> Option<webkit6::FaviconDatabase> {
        self.session.website_data_manager().and_then(|m| m.favicon_database())
    }
}

impl ViewFactory for WebKitFactory {
    type View = webkit6::WebView;

    fn create(&self, url: &str) -> webkit6::WebView {
        let view = webkit6::WebView::builder().network_session(&self.session).build();
        view.set_hexpand(true);
        view.set_vexpand(true);
        view.load_uri(url);
        view
    }
}
