//! What a sidebar redraw has to touch. Page events (title, favicon, load state) arrive
//! many times per second while tabs load; rebuilding every row for each one cost ~9 ms
//! with 50 tabs. `plan` compares what the sidebar shows now with what it showed last time.

use std::collections::HashMap;

use super::{FolderId, Sidebar, TabId};

/// What one tab row shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowState {
    pub title: String,
    pub url: String,
    pub active: bool,
    /// Identity of the favicon texture shown, if any.
    pub icon: Option<u64>,
    /// The agent is working in this tab (purple mark).
    pub working: bool,
}

/// The order and nesting of the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructItem {
    Pin(TabId),
    Folder { id: FolderId, name: String, open: bool },
    FolderTab(TabId),
    Loose(TabId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    structure: Vec<StructItem>,
    rows: HashMap<TabId, RowState>,
    folded: bool,
    /// Everything else drawn outside the rows (address, navigation), hashed by the caller.
    header: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenderPlan {
    Nothing,
    /// Only these rows changed, in sidebar order.
    Rows(Vec<TabId>),
    Rebuild,
}

impl Snapshot {
    pub fn new(
        s: &Sidebar,
        folded: bool,
        header: u64,
        icon: impl Fn(TabId) -> Option<u64>,
        working: Option<TabId>,
    ) -> Snapshot {
        let mut structure: Vec<StructItem> = s.pins().iter().map(|&id| StructItem::Pin(id)).collect();
        for f in s.folders() {
            structure.push(StructItem::Folder {
                id: f.id,
                name: f.name.clone(),
                open: f.open,
            });
            structure.extend(f.tabs.iter().map(|&id| StructItem::FolderTab(id)));
        }
        structure.extend(s.loose().iter().map(|&id| StructItem::Loose(id)));
        let rows = s
            .visual_order()
            .into_iter()
            .filter_map(|id| s.tab(id))
            .map(|t| {
                (
                    t.id,
                    RowState {
                        title: t.display_title(),
                        url: t.url.clone(),
                        active: s.active() == Some(t.id),
                        icon: icon(t.id),
                        working: working == Some(t.id),
                    },
                )
            })
            .collect();
        Snapshot {
            structure,
            rows,
            folded,
            header,
        }
    }

    pub fn row(&self, id: TabId) -> Option<&RowState> {
        self.rows.get(&id)
    }

    fn order(&self) -> impl Iterator<Item = TabId> + '_ {
        self.structure.iter().filter_map(|item| match *item {
            StructItem::Pin(id) | StructItem::FolderTab(id) | StructItem::Loose(id) => Some(id),
            StructItem::Folder { .. } => None,
        })
    }
}

/// `Rebuild` when anything but row contents changed (or nothing was drawn yet).
pub fn plan(prev: Option<&Snapshot>, next: &Snapshot) -> RenderPlan {
    let Some(prev) = prev else { return RenderPlan::Rebuild };
    if prev.structure != next.structure || prev.folded != next.folded || prev.header != next.header {
        return RenderPlan::Rebuild;
    }
    let changed: Vec<TabId> = next
        .order()
        .filter(|id| prev.rows.get(id) != next.rows.get(id))
        .collect();
    if changed.is_empty() {
        RenderPlan::Nothing
    } else {
        RenderPlan::Rows(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(s: &Sidebar) -> Snapshot {
        Snapshot::new(s, false, 0, |_| None, None)
    }

    fn three() -> (Sidebar, TabId, TabId, TabId) {
        let mut s = Sidebar::new();
        let a = s.new_tab("https://a.com");
        let b = s.new_tab("https://b.com");
        let c = s.new_tab("https://c.com");
        (s, a, b, c)
    }

    #[test]
    fn row_reports_what_the_tab_shows() {
        let (s, a, _, c) = three();
        let snap = Snapshot::new(&s, false, 0, |id| (id == a).then_some(7), Some(a));
        let row = snap.row(a).expect("row for a");
        assert_eq!(
            (row.url.as_str(), row.icon, row.working),
            ("https://a.com", Some(7), true)
        );
        assert!(snap.row(c).is_some_and(|r| r.active && r.icon.is_none() && !r.working));
    }

    #[test]
    fn first_render_rebuilds() {
        let (s, ..) = three();
        assert_eq!(plan(None, &snap(&s)), RenderPlan::Rebuild);
    }

    #[test]
    fn same_snapshot_is_nothing() {
        let (s, ..) = three();
        assert_eq!(plan(Some(&snap(&s)), &snap(&s)), RenderPlan::Nothing);
    }

    #[test]
    fn diff_lists_only_changed_rows() {
        let (mut s, a, b, c) = three();
        let before = snap(&s);
        s.set_title(b, "Bê");
        assert_eq!(plan(Some(&before), &snap(&s)), RenderPlan::Rows(vec![b]));
        // Switching the active tab changes two rows, listed in sidebar order (newest first).
        let before = snap(&s);
        s.activate(a);
        assert_eq!(plan(Some(&before), &snap(&s)), RenderPlan::Rows(vec![c, a]));
        let before = snap(&s);
        let with_icon = Snapshot::new(&s, false, 0, |id| (id == a).then_some(7), Some(c));
        assert_eq!(plan(Some(&before), &with_icon), RenderPlan::Rows(vec![c, a]));
    }

    #[test]
    fn diff_detects_structural_changes() {
        let (mut s, a, b, _) = three();
        type Change = Box<dyn Fn(&mut Sidebar)>;
        let structural: Vec<Change> = vec![
            Box::new(move |s| {
                s.pin(a);
            }),
            Box::new(move |s| {
                s.close(b);
            }),
            Box::new(|s| {
                s.new_tab("https://d.com");
            }),
            Box::new(|s| {
                s.add_folder("Pasta");
            }),
        ];
        for change in structural {
            let before = snap(&s);
            change(&mut s);
            assert_eq!(plan(Some(&before), &snap(&s)), RenderPlan::Rebuild);
        }
        let f = s.folders()[0].id;
        let before = snap(&s);
        s.toggle_folder(f);
        assert_eq!(plan(Some(&before), &snap(&s)), RenderPlan::Rebuild);
        let before = snap(&s);
        assert_eq!(
            plan(Some(&before), &Snapshot::new(&s, true, 0, |_| None, None)),
            RenderPlan::Rebuild
        );
        assert_eq!(
            plan(Some(&before), &Snapshot::new(&s, false, 1, |_| None, None)),
            RenderPlan::Rebuild
        );
    }
}
