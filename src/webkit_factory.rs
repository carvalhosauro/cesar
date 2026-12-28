//! `ViewFactory` backed by WebKitGTK: every WebView shares the profile's network session
//! (cookies, storage and cache live in the profile's directories).

use webkit6::prelude::*;

use crate::engine::ViewFactory;
use crate::profile::ProfilePaths;

/// Web (page) process memory limit; above the thresholds WebKit frees caches, and a
/// process past the limit is terminated (the tab reloads when shown).
const WEB_PROCESS_MEMORY_LIMIT_MB: u32 = 1536;
const NETWORK_PROCESS_MEMORY_LIMIT_MB: u32 = 512;
const CONSERVATIVE_THRESHOLD: f64 = 0.33;
const STRICT_THRESHOLD: f64 = 0.5;

pub struct WebKitFactory {
    session: webkit6::NetworkSession,
    context: webkit6::WebContext,
    /// Content-blocker filter applied to every new page, once compiled.
    filter: std::cell::RefCell<Option<webkit6::UserContentFilter>>,
    blocking: std::cell::Cell<bool>,
    /// User scripts added to every new page (agent window: console capture).
    scripts: std::cell::RefCell<Vec<webkit6::UserScript>>,
}

/// Web Inspector (elements, console, network, JS): F12 / Ctrl+Shift+I and
/// "Inspecionar elemento" in the page's context menu.
fn enable_dev_tools(view: &webkit6::WebView) {
    if let Some(settings) = webkit6::prelude::WebViewExt::settings(view) {
        settings.set_enable_developer_extras(true);
    }
}

fn pressure(limit_mb: u32) -> webkit6::MemoryPressureSettings {
    let mut settings = webkit6::MemoryPressureSettings::new();
    settings.set_memory_limit(limit_mb);
    settings.set_conservative_threshold(CONSERVATIVE_THRESHOLD);
    settings.set_strict_threshold(STRICT_THRESHOLD);
    settings
}

impl WebKitFactory {
    pub fn new(paths: &ProfilePaths) -> Self {
        for dir in [&paths.data, &paths.cache] {
            if let Err(e) = std::fs::create_dir_all(dir) {
                gtk::glib::g_warning!("cesar", "cannot create {}: {e}", dir.display());
            }
        }
        Self::with_session(webkit6::NetworkSession::new(paths.data.to_str(), paths.cache.to_str()))
    }

    /// Nothing written to disk (incognito window).
    pub fn ephemeral() -> Self {
        Self::with_session(webkit6::NetworkSession::new_ephemeral())
    }

    fn with_session(session: webkit6::NetworkSession) -> Self {
        webkit6::NetworkSession::set_memory_pressure_settings(&mut pressure(NETWORK_PROCESS_MEMORY_LIMIT_MB));
        let context = webkit6::WebContext::builder()
            .memory_pressure_settings(&pressure(WEB_PROCESS_MEMORY_LIMIT_MB))
            .build();
        // `DocumentBrowser` caps the HTTP disk cache at 75 MB, which five sites fill: revisits
        // and woken tabs downloaded everything again. This one allows 1 GB (docs/performance.md).
        context.set_cache_model(webkit6::CacheModel::WebBrowser);
        if let Some(manager) = session.website_data_manager() {
            manager.set_favicons_enabled(true);
        }
        WebKitFactory {
            session,
            context,
            filter: std::cell::RefCell::new(None),
            blocking: std::cell::Cell::new(true),
            scripts: std::cell::RefCell::new(Vec::new()),
        }
    }

    /// Whether new pages get the content blocker (profile setting "Desligado" = false).
    pub fn set_blocking(&self, on: bool) {
        self.blocking.set(on);
    }

    /// Adds `script` to pages created from now on.
    pub fn add_user_script(&self, script: webkit6::UserScript) {
        self.scripts.borrow_mut().push(script);
    }

    fn add_scripts(&self, view: &webkit6::WebView) {
        if let Some(ucm) = view.user_content_manager() {
            for s in self.scripts.borrow().iter() {
                ucm.add_script(s);
            }
        }
    }

    /// The network session (downloads, website data) of these pages.
    pub fn session(&self) -> &webkit6::NetworkSession {
        &self.session
    }

    pub fn blocking(&self) -> bool {
        self.blocking.get()
    }

    fn add_filter(&self, view: &webkit6::WebView) {
        if !self.blocking.get() {
            return;
        }
        if let (Some(filter), Some(ucm)) = (self.filter.borrow().as_ref(), view.user_content_manager()) {
            ucm.add_filter(filter);
        }
    }

    /// Replaces the content-blocker filter for pages created from now on.
    pub fn set_filter(&self, filter: webkit6::UserContentFilter) {
        self.filter.replace(Some(filter));
    }

    /// A page opened by `parent` (target=_blank, window.open): shares its process and
    /// keeps the opener link, so login popups can talk back to the page.
    pub fn create_related(&self, parent: &webkit6::WebView) -> webkit6::WebView {
        let view = webkit6::WebView::builder().related_view(parent).build();
        enable_dev_tools(&view);
        self.add_filter(&view);
        self.add_scripts(&view);
        view.set_hexpand(true);
        view.set_vexpand(true);
        view
    }

    /// Favicons of pages visited with this profile (also for tabs not loaded yet).
    pub fn favicon_database(&self) -> Option<webkit6::FaviconDatabase> {
        self.session.website_data_manager().and_then(|m| m.favicon_database())
    }
}

impl ViewFactory for WebKitFactory {
    type View = webkit6::WebView;

    fn create(&self, url: &str) -> webkit6::WebView {
        let view = webkit6::WebView::builder()
            .network_session(&self.session)
            .web_context(&self.context)
            .build();
        enable_dev_tools(&view);
        self.add_filter(&view);
        self.add_scripts(&view);
        view.set_hexpand(true);
        view.set_vexpand(true);
        view.load_uri(url);
        view
    }
}
