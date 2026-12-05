//! Tab rows of the last render, kept by tab so page events (title, favicon, the agent's
//! mark) update the row in place instead of rebuilding the whole sidebar.

use std::cell::RefCell;

use super::*;

/// The parts of a tab row that change while its page loads.
pub(super) struct RowWidgets {
    /// Expanded layout only.
    title: Option<gtk::Label>,
    /// Holds the favicon as its first child, and the agent's dot last.
    content: gtk::Box,
    open: gtk::Button,
    bin: SquircleBin,
    folded: bool,
    /// The active row has its own background and no hover controller: an active change
    /// rebuilds instead of patching.
    active: bool,
    /// The agent's pulsing dot while it works in this tab.
    dot: RefCell<Option<gtk::Box>>,
}

impl RowWidgets {
    pub(super) fn new(
        title: Option<gtk::Label>,
        content: gtk::Box,
        open: gtk::Button,
        bin: SquircleBin,
        active: bool,
    ) -> Self {
        RowWidgets {
            folded: title.is_none(),
            title,
            content,
            open,
            bin,
            active,
            dot: RefCell::new(None),
        }
    }

    /// Purple ring and pulsing dot while the agent works in this tab.
    pub(super) fn set_working(&self, on: bool) {
        if on == self.dot.borrow().is_some() {
            return;
        }
        if on {
            let dot = gtk::Box::builder()
                .css_classes(["agent-working"])
                .width_request(8)
                .height_request(8)
                .valign(gtk::Align::Center)
                .halign(gtk::Align::Center)
                .margin_end(if self.folded { 0 } else { 6 })
                .tooltip_text("Claude está usando esta aba")
                .build();
            self.content.append(&dot);
            self.dot.replace(Some(dot));
            self.bin.set_border(
                gdk::RGBA::parse(super::super::agent_bar::AGENT_PURPLE)
                    .ok()
                    .map(|c| (c, 1.0)),
            );
        } else {
            if let Some(dot) = self.dot.take() {
                self.content.remove(&dot);
            }
            self.bin.set_border(None);
        }
    }
}

impl SidebarView {
    /// Updates the title, tooltip, favicon and agent mark of these rows in place. Returns
    /// `false` (the caller rebuilds) when a row isn't on screen or its active state changed.
    pub fn update_rows(&self, s: &Sidebar, ids: &[TabId], icons: &Icons) -> bool {
        let rows = self.rows.borrow();
        let patchable = ids
            .iter()
            .all(|id| rows.get(id).is_some_and(|r| r.active == (s.active() == Some(*id))) && s.tab(*id).is_some());
        if !patchable {
            return false;
        }
        let working = self.working.get();
        for id in ids {
            let (Some(r), Some(tab)) = (rows.get(id), s.tab(*id)) else {
                continue;
            };
            if let Some(title) = &r.title {
                title.set_label(&tab.display_title());
            }
            r.open
                .set_tooltip_text(Some(&if r.folded { tab.display_title() } else { host_of(tab) }));
            if let Some(old) = r.content.first_child() {
                r.content.remove(&old);
            }
            r.content.prepend(&favicon(tab, 16, "favicon-letter", icons.get(id)));
            r.set_working(working == Some(*id));
        }
        true
    }
}
