use std::collections::HashMap;

use super::tab::{Tab, TabId};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct FolderId(pub u64);

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: FolderId,
    pub name: String,
    pub open: bool,
    pub tabs: Vec<TabId>,
}

/// Where a tab lives in the sidebar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Pin(usize),
    Folder(FolderId, usize),
    Loose(usize),
}

/// The last undoable action. Undo puts tabs back where they were without
/// removing anything created since.
enum UndoEntry {
    /// Tabs to put back, and the tab that was active before the action.
    Reinsert(Vec<(Tab, Place)>, Option<TabId>),
    MoveBack(TabId, Place),
    /// A deleted folder and its position; undo pulls its tabs back into it.
    RestoreFolder(Folder, usize),
}

/// Sidebar state: pinned tabs, folders (one level), loose tabs (newest first).
pub struct Sidebar {
    tabs: HashMap<TabId, Tab>,
    pins: Vec<TabId>,
    folders: Vec<Folder>,
    loose: Vec<TabId>,
    active: Option<TabId>,
    next_id: u64,
    undo: Option<UndoEntry>,
    /// Bumped every time a new undoable action replaces the previous one.
    undo_gen: u64,
    /// Tabs by most recent use, most recent first (for Ctrl+Tab).
    recent: Vec<TabId>,
}

impl Default for Sidebar {
    fn default() -> Self {
        Self::new()
    }
}

impl Sidebar {
    pub fn new() -> Self {
        Self::from_parts(vec![], vec![], vec![], vec![], None)
    }

    pub fn from_parts(
        tabs: Vec<Tab>,
        pins: Vec<TabId>,
        folders: Vec<Folder>,
        loose: Vec<TabId>,
        active: Option<TabId>,
    ) -> Self {
        let max_tab = tabs.iter().map(|t| t.id.0).max().unwrap_or(0);
        let mut recent: Vec<TabId> = active.into_iter().collect();
        let mut order = pins.clone();
        for f in &folders {
            order.extend(&f.tabs);
        }
        order.extend(&loose);
        recent.extend(order.into_iter().filter(|id| Some(*id) != active));
        let max_folder = folders.iter().map(|f| f.id.0).max().unwrap_or(0);
        Sidebar {
            tabs: tabs.into_iter().map(|t| (t.id, t)).collect(),
            pins,
            folders,
            loose,
            active,
            next_id: max_tab.max(max_folder) + 1,
            undo: None,
            undo_gen: 0,
            recent,
        }
    }

    pub fn pins(&self) -> &[TabId] {
        &self.pins
    }

    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    pub fn loose(&self) -> &[TabId] {
        &self.loose
    }

    pub fn active(&self) -> Option<TabId> {
        self.active
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.get(&id)
    }

    /// Pins, then folder tabs (in folder order), then loose tabs.
    pub fn visual_order(&self) -> Vec<TabId> {
        let mut order = self.pins.clone();
        for f in &self.folders {
            order.extend(&f.tabs);
        }
        order.extend(&self.loose);
        order
    }

    fn next(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    pub fn new_tab(&mut self, url: &str) -> TabId {
        let id = TabId(self.next());
        self.tabs.insert(
            id,
            Tab {
                id,
                url: url.to_string(),
                title: String::new(),
            },
        );
        self.loose.insert(0, id);
        self.active = Some(id);
        self.touch(id);
        id
    }

    /// Opens a tab at the top of the loose tabs without switching to it.
    pub fn open_in_background(&mut self, url: &str) -> TabId {
        let id = TabId(self.next());
        self.tabs.insert(
            id,
            Tab {
                id,
                url: url.to_string(),
                title: String::new(),
            },
        );
        self.loose.insert(0, id);
        self.recent.push(id);
        id
    }

    pub fn add_folder(&mut self, name: &str) -> FolderId {
        let id = FolderId(self.next());
        self.folders.push(Folder {
            id,
            name: name.to_string(),
            open: false,
            tabs: vec![],
        });
        id
    }

    /// Creates an open folder at the end of the folder list holding `tab`.
    pub fn create_folder_with(&mut self, tab: TabId, name: &str) -> Option<FolderId> {
        if !self.tabs.contains_key(&tab) {
            return None;
        }
        let f = self.add_folder(name);
        self.move_to_folder(tab, f);
        self.toggle_folder(f);
        Some(f)
    }

    /// Moves a tab to `to` (pins, a folder or loose, index clamped). Returns false (and
    /// records nothing) when the tab is unknown or ends up where it already was.
    pub fn move_tab(&mut self, tab: TabId, to: Place) -> bool {
        let Some(from) = self.place_of(tab) else { return false };
        // Dropping on the header of the folder it is already in ("append") changes nothing.
        if let (Place::Folder(f, _), Place::Folder(g, i)) = (from, to)
            && f == g
            && self
                .folders
                .iter()
                .find(|x| x.id == f)
                .is_some_and(|x| i >= x.tabs.len())
        {
            return false;
        }
        self.detach(tab);
        self.insert_at(tab, to);
        if self.place_of(tab) == Some(from) {
            return false;
        }
        self.remember(UndoEntry::MoveBack(tab, from));
        true
    }

    fn place_of(&self, id: TabId) -> Option<Place> {
        if let Some(i) = self.pins.iter().position(|&t| t == id) {
            return Some(Place::Pin(i));
        }
        for f in &self.folders {
            if let Some(i) = f.tabs.iter().position(|&t| t == id) {
                return Some(Place::Folder(f.id, i));
            }
        }
        self.loose.iter().position(|&t| t == id).map(Place::Loose)
    }

    /// Moves a tab (from a folder or the pins) to the top of the loose tabs.
    pub fn move_to_loose(&mut self, tab: TabId) -> bool {
        if !self.tabs.contains_key(&tab) {
            return false;
        }
        self.detach(tab);
        self.loose.insert(0, tab);
        true
    }

    /// Removes the folder; its tabs go to the top of the loose tabs, in folder order.
    pub fn delete_folder(&mut self, id: FolderId) -> bool {
        let Some(i) = self.folders.iter().position(|f| f.id == id) else {
            return false;
        };
        let folder = self.folders.remove(i);
        for (k, tab) in folder.tabs.iter().enumerate() {
            self.loose.insert(k, *tab);
        }
        self.remember(UndoEntry::RestoreFolder(folder, i));
        true
    }

    /// Renames a folder; the name is trimmed and may not be empty.
    pub fn rename_folder(&mut self, id: FolderId, name: &str) -> bool {
        let name = name.trim();
        match self.folders.iter_mut().find(|f| f.id == id) {
            Some(f) if !name.is_empty() => {
                f.name = name.to_string();
                true
            }
            _ => false,
        }
    }

    /// Archives every loose tab except `keep`. Returns how many were archived.
    #[expect(
        clippy::expect_used,
        reason = "every id in the sidebar order is a key of `tabs` (model invariant)"
    )]
    pub fn close_others(&mut self, keep: TabId) -> usize {
        let previous = self.active;
        let others: Vec<(usize, TabId)> = self
            .loose
            .iter()
            .copied()
            .enumerate()
            .filter(|&(_, id)| id != keep)
            .collect();
        if others.is_empty() {
            return 0;
        }
        let removed: Vec<(Tab, Place)> = others
            .iter()
            .map(|&(i, id)| (self.tabs.remove(&id).expect("tab present"), Place::Loose(i)))
            .collect();
        self.loose.retain(|id| self.tabs.contains_key(id));
        self.recent.retain(|id| self.tabs.contains_key(id));
        if self.active.is_some_and(|a| !self.tabs.contains_key(&a)) {
            self.active = Some(keep).filter(|k| self.tabs.contains_key(k));
        }
        self.remember(UndoEntry::Reinsert(removed, previous));
        others.len()
    }

    pub fn move_to_folder(&mut self, tab: TabId, folder: FolderId) -> bool {
        if !self.tabs.contains_key(&tab) || !self.folders.iter().any(|f| f.id == folder) {
            return false;
        }
        self.detach(tab);
        if let Some(f) = self.folders.iter_mut().find(|f| f.id == folder) {
            f.tabs.push(tab);
        }
        true
    }

    pub fn activate(&mut self, id: TabId) -> bool {
        if !self.tabs.contains_key(&id) {
            return false;
        }
        self.active = Some(id);
        self.touch(id);
        true
    }

    /// Tabs by most recent use, most recent first.
    pub fn recent_order(&self) -> Vec<TabId> {
        self.recent
            .iter()
            .copied()
            .filter(|id| self.tabs.contains_key(id))
            .collect()
    }

    fn touch(&mut self, id: TabId) {
        self.recent.retain(|&t| t != id);
        self.recent.insert(0, id);
    }

    #[expect(
        clippy::expect_used,
        reason = "every id in the sidebar order is a key of `tabs` (model invariant)"
    )]
    pub fn close(&mut self, id: TabId) -> bool {
        if !self.tabs.contains_key(&id) {
            return false;
        }
        let order = self.visual_order();
        let pos = order.iter().position(|&t| t == id);
        let Some(place) = self.detach(id) else { return false };
        let tab = self.tabs.remove(&id).expect("tab present");
        self.recent.retain(|&t| t != id);
        if self.active == Some(id) {
            self.active = pos.and_then(|p| order.get(p + 1).copied().or_else(|| p.checked_sub(1).map(|q| order[q])));
        }
        // Undoing a single close re-activates the restored tab, so no previous tab is needed.
        self.remember(UndoEntry::Reinsert(vec![(tab, place)], None));
        true
    }

    pub fn pin(&mut self, id: TabId) -> bool {
        if !self.tabs.contains_key(&id) || self.pins.contains(&id) {
            return false;
        }
        let Some(place) = self.detach(id) else { return false };
        self.pins.push(id);
        self.remember(UndoEntry::MoveBack(id, place));
        true
    }

    pub fn unpin(&mut self, id: TabId) -> bool {
        let Some(i) = self.pins.iter().position(|&t| t == id) else {
            return false;
        };
        self.pins.remove(i);
        self.loose.insert(0, id);
        self.remember(UndoEntry::MoveBack(id, Place::Pin(i)));
        true
    }

    pub fn toggle_folder(&mut self, id: FolderId) -> bool {
        match self.folders.iter_mut().find(|f| f.id == id) {
            Some(f) => {
                f.open = !f.open;
                true
            }
            None => false,
        }
    }

    /// Archives every loose tab. Returns how many were archived.
    #[expect(
        clippy::expect_used,
        reason = "every id in the sidebar order is a key of `tabs` (model invariant)"
    )]
    pub fn clear_loose(&mut self) -> usize {
        let n = self.loose.len();
        if n == 0 {
            return 0;
        }
        let previous = self.active;
        let removed: Vec<(Tab, Place)> = std::mem::take(&mut self.loose)
            .into_iter()
            .enumerate()
            .map(|(i, id)| (self.tabs.remove(&id).expect("tab present"), Place::Loose(i)))
            .collect();
        if let Some(a) = self.active
            && !self.tabs.contains_key(&a)
        {
            self.active = self.visual_order().first().copied();
        }
        self.remember(UndoEntry::Reinsert(removed, previous));
        n
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.take() {
            None => false,
            Some(UndoEntry::Reinsert(mut entries, previous)) => {
                entries.sort_by_key(|(_, p)| place_index(*p));
                let single = entries.len() == 1;
                for (tab, place) in entries {
                    let id = tab.id;
                    self.tabs.insert(id, tab);
                    self.insert_at(id, place);
                    if single {
                        self.active = Some(id);
                        self.touch(id);
                    } else if !self.recent.contains(&id) {
                        self.recent.push(id);
                    }
                }
                if !single && let Some(prev) = previous.filter(|p| self.tabs.contains_key(p)) {
                    self.active = Some(prev);
                }
                true
            }
            Some(UndoEntry::RestoreFolder(folder, index)) => {
                let tabs: Vec<TabId> = folder
                    .tabs
                    .iter()
                    .copied()
                    .filter(|t| self.tabs.contains_key(t))
                    .collect();
                for t in &tabs {
                    self.detach(*t);
                }
                let index = index.min(self.folders.len());
                self.folders.insert(index, Folder { tabs, ..folder });
                true
            }
            Some(UndoEntry::MoveBack(id, place)) => {
                if !self.tabs.contains_key(&id) {
                    return false;
                }
                self.detach(id);
                self.insert_at(id, place);
                true
            }
        }
    }

    /// Identifies the current undoable action; a toast keeps it so its button
    /// only undoes the action it announced.
    pub fn undo_token(&self) -> u64 {
        self.undo_gen
    }

    /// Undoes only if `token` still names the latest undoable action.
    pub fn undo_if(&mut self, token: u64) -> bool {
        token == self.undo_gen && self.undo()
    }

    fn remember(&mut self, entry: UndoEntry) {
        self.undo_gen += 1;
        self.undo = Some(entry);
    }

    /// Returns whether the title changed.
    pub fn set_title(&mut self, id: TabId, title: &str) -> bool {
        match self.tabs.get_mut(&id) {
            Some(t) if t.title != title => {
                t.title = title.to_string();
                true
            }
            _ => false,
        }
    }

    /// Returns whether the URL changed.
    pub fn set_url(&mut self, id: TabId, url: &str) -> bool {
        match self.tabs.get_mut(&id) {
            Some(t) if t.url != url => {
                t.url = url.to_string();
                true
            }
            _ => false,
        }
    }

    /// Removes the tab from whichever list holds it and says where it was.
    fn detach(&mut self, id: TabId) -> Option<Place> {
        if let Some(i) = self.pins.iter().position(|&t| t == id) {
            self.pins.remove(i);
            return Some(Place::Pin(i));
        }
        for f in &mut self.folders {
            if let Some(i) = f.tabs.iter().position(|&t| t == id) {
                f.tabs.remove(i);
                return Some(Place::Folder(f.id, i));
            }
        }
        if let Some(i) = self.loose.iter().position(|&t| t == id) {
            self.loose.remove(i);
            return Some(Place::Loose(i));
        }
        None
    }

    /// Puts the tab at `place`, clamping the index; a missing folder falls back to the top of loose.
    fn insert_at(&mut self, id: TabId, place: Place) {
        match place {
            Place::Pin(i) => {
                let i = i.min(self.pins.len());
                self.pins.insert(i, id);
            }
            Place::Loose(i) => {
                let i = i.min(self.loose.len());
                self.loose.insert(i, id);
            }
            Place::Folder(fid, i) => match self.folders.iter_mut().find(|f| f.id == fid) {
                Some(f) => {
                    let i = i.min(f.tabs.len());
                    f.tabs.insert(i, id);
                }
                None => self.loose.insert(0, id),
            },
        }
    }
}

fn place_index(p: Place) -> usize {
    match p {
        Place::Pin(i) | Place::Loose(i) | Place::Folder(_, i) => i,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_tab_goes_to_top_of_loose_and_activates() {
        let mut s = Sidebar::new();
        let a = s.new_tab("https://a.com");
        let b = s.new_tab("https://b.com");
        assert_eq!(s.loose(), &[b, a]);
        assert_eq!(s.active(), Some(b));
    }

    #[test]
    fn close_active_activates_next_then_previous() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let b = s.new_tab("b");
        let c = s.new_tab("c"); // loose = [c, b, a]
        s.activate(b);
        s.close(b);
        assert_eq!(s.active(), Some(a));
        s.close(a);
        assert_eq!(s.active(), Some(c));
    }

    #[test]
    fn close_last_tab_leaves_no_active() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        assert!(s.close(a));
        assert_eq!(s.active(), None);
        assert!(s.visual_order().is_empty());
        let b = s.new_tab("b");
        assert_eq!(s.active(), Some(b));
    }

    #[test]
    fn pin_twice_does_not_duplicate() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        assert!(s.pin(a));
        assert!(!s.pin(a));
        assert_eq!(s.pins(), &[a]);
        assert!(s.loose().is_empty());
    }

    #[test]
    fn unpin_returns_to_top_of_loose() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let b = s.new_tab("b");
        s.pin(a);
        s.unpin(a);
        assert_eq!(s.loose(), &[a, b]);
        assert!(s.pins().is_empty());
    }

    #[test]
    fn close_tab_inside_folder() {
        let mut s = Sidebar::new();
        let f = s.add_folder("Referências");
        let a = s.new_tab("a");
        s.move_to_folder(a, f);
        assert!(s.close(a));
        assert!(s.folders()[0].tabs.is_empty());
    }

    #[test]
    fn clear_loose_keeps_pins_and_folders_and_undo_restores() {
        let mut s = Sidebar::new();
        let f = s.add_folder("F");
        let p = s.new_tab("p");
        s.pin(p);
        let x = s.new_tab("x");
        s.move_to_folder(x, f);
        let a = s.new_tab("a");
        let b = s.new_tab("b");
        assert_eq!(s.clear_loose(), 2);
        assert!(s.loose().is_empty());
        assert_eq!(s.pins(), &[p]);
        assert_eq!(s.folders()[0].tabs, vec![x]);
        assert!(s.undo());
        assert_eq!(s.loose(), &[b, a]);
    }

    #[test]
    fn undo_close_keeps_tabs_opened_after() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        s.close(a);
        let n = s.new_tab("n");
        assert!(s.undo());
        assert!(s.tab(a).is_some());
        assert!(s.tab(n).is_some());
        assert!(!s.undo());
    }

    #[test]
    fn operations_on_unknown_ids_return_false() {
        let mut s = Sidebar::new();
        assert!(!s.close(TabId(99)));
        assert!(!s.pin(TabId(99)));
        assert!(!s.unpin(TabId(99)));
        assert!(!s.toggle_folder(FolderId(99)));
        assert!(!s.undo());
    }

    #[test]
    fn stale_undo_token_does_not_undo_a_later_action() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let b = s.new_tab("b");
        s.close(a);
        let close_token = s.undo_token();
        s.pin(b);
        assert!(!s.undo_if(close_token));
        assert_eq!(s.pins(), &[b]);
        assert!(s.tab(a).is_none());
        assert!(s.undo_if(s.undo_token()));
        assert!(s.pins().is_empty());
    }

    #[test]
    fn undo_clear_restores_the_active_tab() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let _b = s.new_tab("b");
        s.activate(a);
        s.clear_loose();
        assert_eq!(s.active(), None);
        assert!(s.undo());
        assert_eq!(s.active(), Some(a));
    }

    #[test]
    fn set_title_reports_whether_the_shown_title_changed() {
        let mut s = Sidebar::new();
        let a = s.new_tab("https://a.com");
        assert!(s.set_title(a, "A"));
        assert!(!s.set_title(a, "A"));
        assert!(!s.set_url(a, "https://a.com"));
        assert!(s.set_url(a, "https://b.com"));
    }

    #[test]
    fn recent_order_tracks_activation_close_and_new_tabs() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let b = s.new_tab("b");
        let c = s.new_tab("c");
        s.activate(a);
        assert_eq!(s.recent_order(), vec![a, c, b]);
        s.close(c);
        assert_eq!(s.recent_order(), vec![a, b]);
        let d = s.new_tab("d");
        assert_eq!(s.recent_order(), vec![d, a, b]);
    }

    #[test]
    fn recent_order_includes_restored_tabs_once() {
        let t = |id| Tab {
            id: TabId(id),
            url: "u".into(),
            title: String::new(),
        };
        let s = Sidebar::from_parts(vec![t(1), t(2)], vec![TabId(1)], vec![], vec![TabId(2)], Some(TabId(2)));
        assert_eq!(s.recent_order(), vec![TabId(2), TabId(1)]);
    }

    #[test]
    fn create_folder_with_moves_the_tab_into_a_new_open_folder() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let f = s.create_folder_with(a, "Nova pasta").unwrap();
        assert!(s.loose().is_empty());
        assert_eq!(s.folders()[0].id, f);
        assert_eq!(s.folders()[0].tabs, vec![a]);
        assert!(s.folders()[0].open);
        assert!(s.create_folder_with(TabId(99), "x").is_none());
    }

    #[test]
    fn delete_folder_sends_its_tabs_to_the_top_of_loose() {
        let mut s = Sidebar::new();
        let x = s.new_tab("x");
        let a = s.new_tab("a");
        let b = s.new_tab("b");
        let f = s.add_folder("F");
        s.move_to_folder(a, f);
        s.move_to_folder(b, f);
        assert!(s.delete_folder(f));
        assert!(s.folders().is_empty());
        assert_eq!(s.loose(), &[a, b, x]);
        assert!(!s.delete_folder(f));
    }

    #[test]
    fn close_others_keeps_pins_folders_and_the_kept_tab_and_is_undoable() {
        let mut s = Sidebar::new();
        let p = s.new_tab("p");
        s.pin(p);
        let a = s.new_tab("a");
        let b = s.new_tab("b");
        let c = s.new_tab("c");
        assert_eq!(s.close_others(b), 2);
        assert_eq!(s.loose(), &[b]);
        assert_eq!(s.pins(), &[p]);
        assert!(s.undo());
        assert_eq!(s.loose(), &[c, b, a]);
    }

    #[test]
    fn move_to_loose_takes_a_tab_out_of_its_folder_to_the_top() {
        let mut s = Sidebar::new();
        let x = s.new_tab("x");
        let a = s.new_tab("a");
        let f = s.create_folder_with(a, "F").unwrap();
        assert!(s.move_to_loose(a));
        assert!(s.folders().iter().find(|g| g.id == f).unwrap().tabs.is_empty());
        assert_eq!(s.loose(), &[a, x]);
        assert!(!s.move_to_loose(TabId(99)));
    }

    #[test]
    fn rename_folder_trims_and_rejects_empty() {
        let mut s = Sidebar::new();
        let f = s.add_folder("Nova pasta");
        assert!(s.rename_folder(f, "  Projeto Cesar "));
        assert_eq!(s.folders()[0].name, "Projeto Cesar");
        assert!(!s.rename_folder(f, "   "));
        assert_eq!(s.folders()[0].name, "Projeto Cesar");
        assert!(!s.rename_folder(FolderId(99), "x"));
    }

    #[test]
    fn delete_folder_is_undoable() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let f = s.create_folder_with(a, "F").unwrap();
        s.delete_folder(f);
        assert!(s.undo());
        assert_eq!(s.folders().len(), 1);
        assert_eq!(s.folders()[0].tabs, vec![a]);
        assert!(s.loose().is_empty());
    }

    #[test]
    fn background_tab_goes_on_top_without_activating() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let b = s.open_in_background("b");
        assert_eq!(s.loose(), &[b, a]);
        assert_eq!(s.active(), Some(a));
        assert_eq!(s.recent_order(), vec![a, b]);
    }

    #[test]
    fn move_tab_reorders_loose() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let b = s.new_tab("b");
        let c = s.new_tab("c"); // [c, b, a]
        assert!(s.move_tab(a, Place::Loose(0)));
        assert_eq!(s.loose(), &[a, c, b]);
    }

    #[test]
    fn move_tab_into_folder_and_pins() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let b = s.new_tab("b");
        let f = s.add_folder("F");
        assert!(s.move_tab(a, Place::Folder(f, 0)));
        assert_eq!(s.folders()[0].tabs, vec![a]);
        assert!(s.move_tab(b, Place::Pin(0)));
        assert_eq!(s.pins(), &[b]);
        assert!(s.loose().is_empty());
    }

    #[test]
    fn move_to_same_place_is_a_no_op() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let _b = s.new_tab("b"); // [b, a]
        assert!(!s.move_tab(a, Place::Loose(1)));
        assert_eq!(s.loose().len(), 2);
        assert!(!s.move_tab(TabId(99), Place::Loose(0)));
    }

    #[test]
    fn dropping_on_own_folder_header_is_a_no_op() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let b = s.new_tab("b");
        let f = s.create_folder_with(a, "F").unwrap();
        s.move_to_folder(b, f); // [a, b]
        let token = s.undo_token();
        assert!(!s.move_tab(a, Place::Folder(f, 2)));
        assert_eq!(s.folders()[0].tabs, vec![a, b]);
        assert_eq!(s.undo_token(), token);
    }

    #[test]
    fn move_tab_is_undoable() {
        let mut s = Sidebar::new();
        let a = s.new_tab("a");
        let _b = s.new_tab("b");
        s.move_tab(a, Place::Pin(0));
        assert!(s.undo());
        assert!(s.pins().is_empty());
        assert_eq!(s.loose()[1], a);
    }

    #[test]
    fn from_parts_continues_ids() {
        let t = Tab {
            id: TabId(7),
            url: "u".into(),
            title: String::new(),
        };
        let mut s = Sidebar::from_parts(vec![t], vec![], vec![], vec![TabId(7)], Some(TabId(7)));
        assert_eq!(s.new_tab("x"), TabId(8));
    }
}
