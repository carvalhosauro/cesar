//! Session and history persistence of the window: debounced saves and visits.

use super::*;

/// Saves the session `SAVE_DEBOUNCE_MS` after the last change.
pub(super) fn schedule_save(inner: &Shared) {
    if let Some(id) = inner.save_source.take() {
        id.remove();
    }
    let weak = Rc::downgrade(inner);
    let id = gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(SAVE_DEBOUNCE_MS), move || {
        if let Some(inner) = weak.upgrade() {
            inner.save_source.take(); // this source has fired; don't remove it again
            save_now(&inner);
        }
    });
    inner.save_source.replace(Some(id));
}

/// Saves immediately. Failures are logged, never fatal.
pub(super) fn save_now(inner: &Shared) {
    if let Some(id) = inner.save_source.take() {
        id.remove();
    }
    let mut slot = inner.store.borrow_mut();
    let Some(store) = slot.as_mut() else { return };
    match crate::perf::time(|c| &mut c.save_us, || store.save(&inner.sidebar.borrow())) {
        Ok(()) => crate::perf::count(|c| c.saves += 1),
        Err(e) => gtk::glib::g_warning!("cesar", "cannot save session: {e:?}"),
    }
}

/// Adds the page to the profile's history (http/https only).
pub(super) fn record_visit(inner: &Shared, view: &webkit6::WebView) {
    let Some(uri) = view.uri() else { return };
    if !(uri.starts_with("http://") || uri.starts_with("https://")) {
        return;
    }
    let title = view.title().map_or_default(|t| t.to_string());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    if let Some(store) = inner.store.borrow_mut().as_mut()
        && let Err(e) = store.add_visit(&uri, &title, now)
    {
        gtk::glib::g_warning!("cesar", "cannot record visit: {e:?}");
    }
}
