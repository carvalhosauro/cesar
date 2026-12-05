//! Keeps one view (WebView) per tab, created only when the tab is first shown.

use std::collections::HashMap;

use crate::model::TabId;

pub trait ViewFactory {
    type View: Clone;
    fn create(&self, url: &str) -> Self::View;
}

pub struct Engine<F: ViewFactory> {
    factory: F,
    views: HashMap<TabId, F::View>,
}

impl<F: ViewFactory> Engine<F> {
    pub fn new(factory: F) -> Self {
        Engine {
            factory,
            views: HashMap::new(),
        }
    }

    /// Returns the tab's view, creating (and loading `url`) only the first time.
    pub fn show(&mut self, id: TabId, url: &str) -> F::View {
        let factory = &self.factory;
        self.views.entry(id).or_insert_with(|| factory.create(url)).clone()
    }

    /// Tabs whose view (page) is loaded.
    pub fn ids(&self) -> Vec<TabId> {
        self.views.keys().copied().collect()
    }

    pub fn view(&self, id: TabId) -> Option<&F::View> {
        self.views.get(&id)
    }

    pub fn factory(&self) -> &F {
        &self.factory
    }

    /// Registers a view created elsewhere (e.g. a page opened by another page) for `id`.
    pub fn adopt(&mut self, id: TabId, view: F::View) {
        self.views.insert(id, view);
    }

    pub fn drop_view(&mut self, id: TabId) -> Option<F::View> {
        self.views.remove(&id)
    }

    pub fn has_view(&self, id: TabId) -> bool {
        self.views.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.views.len()
    }

    pub fn is_empty(&self) -> bool {
        self.views.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::TabId;
    use std::cell::Cell;
    use std::rc::Rc;

    struct CountingFactory {
        calls: Rc<Cell<usize>>,
    }

    impl CountingFactory {
        fn new() -> (Self, Rc<Cell<usize>>) {
            let calls = Rc::new(Cell::new(0));
            (CountingFactory { calls: calls.clone() }, calls)
        }
    }

    impl ViewFactory for CountingFactory {
        type View = String;
        fn create(&self, url: &str) -> String {
            self.calls.set(self.calls.get() + 1);
            url.to_string()
        }
    }

    #[test]
    fn show_creates_view_once_per_tab() {
        let (f, calls) = CountingFactory::new();
        let mut e = Engine::new(f);
        e.show(TabId(1), "a");
        e.show(TabId(1), "a");
        e.show(TabId(2), "b");
        assert_eq!(calls.get(), 2);
        assert_eq!(e.len(), 2);
    }

    #[test]
    fn tabs_never_shown_have_no_view() {
        let (f, _) = CountingFactory::new();
        let mut e = Engine::new(f);
        e.show(TabId(1), "a");
        assert!(!e.has_view(TabId(2)));
    }

    #[test]
    fn drop_view_then_show_recreates() {
        let (f, calls) = CountingFactory::new();
        let mut e = Engine::new(f);
        e.show(TabId(1), "a");
        assert!(e.drop_view(TabId(1)).is_some());
        e.show(TabId(1), "a");
        assert_eq!(calls.get(), 2);
    }
}
