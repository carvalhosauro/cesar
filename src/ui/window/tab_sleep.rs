//! Putting idle tabs to sleep (their page unloaded): every `SLEEP_CHECK_SECONDS`, right
//! after a page finishes loading (opening many tabs used to keep all of them awake until
//! the next check: a 2.1 GB peak for 20 sites), and at once on system memory pressure.

use super::*;
use crate::sleep::{AwakeTab, Pressure, policy_for, tabs_to_sleep, total_ram_mb};

thread_local! {
    static TOTAL_RAM_MB: u64 = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|m| total_ram_mb(&m))
        .unwrap_or(0);
}

/// Unloads the pages of idle tabs (see `policy_for`); they reload when shown again.
pub(super) fn sleep_idle_tabs(inner: &Shared) {
    sleep_tabs(inner, Pressure::None);
}

fn sleep_tabs(inner: &Shared, pressure: Pressure) {
    let active = inner.sidebar.borrow().active();
    // The agent's working tab keeps its page (typed values, refs) between calls.
    let agent_tab = inner.agent_current.get();
    let now = std::time::Instant::now();
    let awake: Vec<AwakeTab> = {
        let engine = inner.engine.borrow();
        let last_used = inner.last_used.borrow();
        engine
            .ids()
            .into_iter()
            .map(|id| AwakeTab {
                id,
                last_used: last_used.get(&id).copied().unwrap_or(now),
                playing_audio: engine
                    .view(id)
                    .is_some_and(webkit6::prelude::WebViewExt::is_playing_audio),
            })
            .collect()
    };
    let policy = policy_for(TOTAL_RAM_MB.with(|m| *m), pressure);
    for id in tabs_to_sleep(&policy, now, &awake, active)
        .into_iter()
        .filter(|id| Some(*id) != agent_tab)
    {
        drop_view(inner, id);
        inner.last_used.borrow_mut().remove(&id);
    }
}

/// A sleep check on the next idle (not inside the page's own signal).
pub(super) fn sleep_soon(inner: &Shared) {
    let weak = Rc::downgrade(inner);
    gtk::glib::idle_add_local_once(move || {
        if let Some(inner) = weak.upgrade() {
            sleep_idle_tabs(&inner);
        }
    });
}

/// `low-memory-warning` from the system: one immediate, stricter sleep pass. The monitor
/// has no "pressure over" signal, so the stricter policy is not kept afterwards.
pub(super) fn watch_memory(inner: &Shared) {
    let monitor = gtk::gio::MemoryMonitor::dup_default();
    let weak = Rc::downgrade(inner);
    let handler = monitor.connect_low_memory_warning(move |_, level| {
        let Some(inner) = weak.upgrade() else { return };
        let pressure = match level {
            gtk::gio::MemoryMonitorWarningLevel::Critical => Pressure::Critical,
            _ => Pressure::Low,
        };
        sleep_tabs(&inner, pressure);
    });
    // The monitor is shared by the whole app: disconnect when this window goes.
    let handler = RefCell::new(Some(handler));
    inner.window.connect_destroy(move |_| {
        if let Some(id) = handler.take() {
            monitor.disconnect(id);
        }
    });
}
