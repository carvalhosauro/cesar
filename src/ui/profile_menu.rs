//! Profile switcher: an upward popover from the sidebar footer with search, the profile
//! list, quick-create and the incognito window. Every row is reachable with ↑↓.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib, pango};

use super::metrics::*;
use super::palette::AnimBin;
use super::squircle_bin::SquircleBin;
use crate::profiles::Profiles;
use crate::text::fold;

const MENU_WIDTH: i32 = 268;
const OPEN_MS: u32 = 220;
const CLOSE_MS: u32 = 150;
/// Gap between the footer button and the card (popover offset).
const ANCHOR_GAP: i32 = 6;

#[derive(Clone, PartialEq, Debug)]
pub enum MenuRow {
    Profile {
        id: String,
        name: String,
        color: String,
        /// "busca · bloqueio", e.g. "DuckDuckGo · Padrão".
        detail: String,
        current: bool,
    },
    /// Quick-create with the typed name.
    CreateNamed(String),
    CreateBlank,
    Incognito,
}

impl MenuRow {
    pub fn title(&self) -> String {
        match self {
            MenuRow::Profile { name, .. } => name.clone(),
            MenuRow::CreateNamed(q) => format!("Criar perfil “{q}”"),
            MenuRow::CreateBlank => "Criar perfil…".into(),
            MenuRow::Incognito => "Janela anônima".into(),
        }
    }
}

/// Rows for `query`: matching profiles, `Criar perfil “q”` unless a profile has exactly
/// that name, then the fixed `Criar perfil…` and `Janela anônima`.
pub fn menu_rows(profiles: &Profiles, current: &str, query: &str) -> Vec<MenuRow> {
    let q = query.trim();
    let mut rows: Vec<MenuRow> = profiles
        .search(q)
        .into_iter()
        .map(|p| MenuRow::Profile {
            id: p.id.clone(),
            name: p.name.clone(),
            color: p.color.clone(),
            detail: format!("{} · {}", p.engine.label(), p.block.label()),
            current: p.id == current,
        })
        .collect();
    if !q.is_empty() && !profiles.list.iter().any(|p| fold(&p.name) == fold(q)) {
        rows.push(MenuRow::CreateNamed(q.to_string()));
    }
    rows.push(MenuRow::CreateBlank);
    rows.push(MenuRow::Incognito);
    rows
}

/// What the user chose in the menu.
#[derive(Clone, Debug, PartialEq)]
pub enum ProfilePick {
    Switch(String),
    Edit(String),
    /// Open the profile form with this name filled in (may be empty).
    Create(String),
    Incognito,
}

pub fn parse_color(hex: &str) -> gdk::RGBA {
    gdk::RGBA::parse(hex).unwrap_or_else(|_| accent())
}

/// Round colour dot of a profile.
pub fn color_dot(color: gdk::RGBA, size: i32) -> SquircleBin {
    let dot = SquircleBin::new(f64::from(size) / 2.0);
    dot.set_background(Some(color));
    dot.set_size_request(size, size);
    dot.set_valign(gtk::Align::Center);
    dot.set_halign(gtk::Align::Center);
    dot
}

struct State {
    profiles: RefCell<Profiles>,
    current: RefCell<String>,
    items: RefCell<Vec<MenuRow>>,
    rows: RefCell<Vec<SquircleBin>>,
    selected: Cell<usize>,
    open: Cell<bool>,
    keyboard_nav: Cell<bool>,
    animation: RefCell<Option<adw::TimedAnimation>>,
    /// Chosen while closing; delivered when the close animation ends.
    pending: RefCell<Option<ProfilePick>>,
}

#[derive(Clone)]
pub struct ProfileMenu {
    popover: gtk::Popover,
    anim: AnimBin,
    entry: gtk::Entry,
    list: gtk::Box,
    state: Rc<State>,
    on_pick: Rc<dyn Fn(ProfilePick)>,
}

impl ProfileMenu {
    /// A menu anchored above `anchor` (the sidebar footer button).
    pub fn new(anchor: &impl IsA<gtk::Widget>, on_pick: impl Fn(ProfilePick) + 'static) -> Self {
        let entry = gtk::Entry::builder()
            .placeholder_text("Buscar perfil…")
            .css_classes(["profile-search"])
            .hexpand(true)
            .build();
        let list = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .build();
        let col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .margin_start(6)
            .margin_end(6)
            .margin_top(6)
            .margin_bottom(6)
            .width_request(MENU_WIDTH)
            .build();
        col.append(
            &gtk::Label::builder()
                .label("Perfis")
                .xalign(0.0)
                .margin_start(10)
                .margin_top(4)
                .css_classes(["palette-section"])
                .build(),
        );
        col.append(&entry);
        col.append(&list);
        let card = SquircleBin::new(POPOVER_RADIUS);
        card.set_background(Some(gdk::RGBA::new(0.15, 0.15, 0.165, 0.98)));
        card.set_border(Some((gdk::RGBA::new(1.0, 1.0, 1.0, 0.10), 1.0)));
        card.set_child(Some(&col));
        let anim = AnimBin::new(&card);
        let popover = gtk::Popover::builder()
            .child(&anim)
            .position(gtk::PositionType::Top)
            .has_arrow(false)
            .css_classes(["bare-popover"])
            .build();
        popover.set_offset(0, -ANCHOR_GAP);
        popover.set_parent(anchor.as_ref());
        let menu = ProfileMenu {
            popover,
            anim,
            entry,
            list,
            state: Rc::new(State {
                profiles: RefCell::new(Profiles::default_set()),
                current: RefCell::new(String::new()),
                items: RefCell::new(Vec::new()),
                rows: RefCell::new(Vec::new()),
                selected: Cell::new(0),
                open: Cell::new(false),
                keyboard_nav: Cell::new(false),
                animation: RefCell::new(None),
                pending: RefCell::new(None),
            }),
            on_pick: Rc::new(on_pick),
        };
        menu.wire();
        menu
    }

    /// Detaches the popover from its button (window teardown).
    pub fn destroy(&self) {
        self.popover.popdown();
        self.popover.unparent();
    }

    pub fn is_open(&self) -> bool {
        self.state.open.get()
    }

    fn wire(&self) {
        let m = self.clone();
        self.entry.connect_changed(move |_| {
            m.state.selected.set(0);
            m.refill();
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let m = self.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if !m.state.open.get() {
                return glib::Propagation::Stop;
            }
            let n = m.state.rows.borrow().len();
            match key {
                gdk::Key::Escape => m.close(),
                gdk::Key::Down if n > 0 => {
                    m.state.keyboard_nav.set(true);
                    m.select((m.state.selected.get() + 1) % n);
                }
                gdk::Key::Up if n > 0 => {
                    m.state.keyboard_nav.set(true);
                    m.select((m.state.selected.get() + n - 1) % n);
                }
                gdk::Key::Return | gdk::Key::KP_Enter => m.activate(m.state.selected.get()),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.entry.add_controller(keys);
        let moved = gtk::EventControllerMotion::new();
        let m = self.clone();
        moved.connect_motion(move |_, _, _| m.state.keyboard_nav.set(false));
        self.anim.add_controller(moved);
        // Closed from outside (click elsewhere): no animation left to run.
        let m = self.clone();
        self.popover.connect_closed(move |_| {
            m.state.open.set(false);
            if let Some(a) = m.state.animation.take() {
                a.pause();
            }
            m.anim.set_progress(0.0);
            // After the popover has handed focus back: a form opened from the pick
            // keeps the focus instead of losing it to the page.
            if let Some(pick) = m.state.pending.take() {
                let on_pick = m.on_pick.clone();
                glib::idle_add_local_once(move || on_pick(pick));
            }
        });
    }

    /// Opens the menu over `profiles`, `current` marked, search empty and focused.
    pub fn open(&self, profiles: &Profiles, current: &str) {
        // Still shrinking away with a pick to deliver: let it finish, don't drop the pick.
        if self.state.open.get() || self.state.pending.borrow().is_some() {
            return;
        }
        self.state.open.set(true);
        self.state.profiles.replace(profiles.clone());
        self.state.current.replace(current.to_string());
        self.entry.set_text("");
        self.state.selected.set(0);
        self.refill();
        // Grow from the button below the card.
        let (_, natural, _, _) = self.anim.measure(gtk::Orientation::Vertical, MENU_WIDTH);
        self.anim
            .set_from((0.0, f64::from(natural) / 2.0 + f64::from(ANCHOR_GAP) + 16.0));
        self.anim.set_progress(0.0);
        self.popover.popup();
        self.entry.grab_focus();
        self.animate(1.0, OPEN_MS, adw::Easing::EaseOutCubic);
    }

    /// Shrinks back into the button, then hides.
    pub fn close(&self) {
        if !self.state.open.replace(false) {
            return;
        }
        self.animate(0.0, CLOSE_MS, adw::Easing::EaseInCubic);
    }

    fn animate(&self, to: f64, ms: u32, easing: adw::Easing) {
        if let Some(old) = self.state.animation.take() {
            old.pause();
        }
        let bin = self.anim.downgrade();
        let target = adw::CallbackAnimationTarget::new(move |v| {
            if let Some(b) = bin.upgrade() {
                b.set_progress(v);
            }
        });
        let a = adw::TimedAnimation::new(&self.anim, self.anim.progress(), to, ms, target);
        a.set_easing(easing);
        if to == 0.0 {
            let pop = self.popover.downgrade();
            let state = self.state.clone();
            a.connect_done(move |_| {
                if !state.open.get()
                    && let Some(p) = pop.upgrade()
                {
                    p.popdown();
                }
            });
        }
        a.play();
        self.state.animation.replace(Some(a));
    }

    fn pick(&self, pick: ProfilePick) {
        self.state.pending.replace(Some(pick));
        self.close();
    }

    fn activate(&self, index: usize) {
        let item = self.state.items.borrow().get(index).cloned();
        let pick = match item {
            Some(MenuRow::Profile { id, .. }) => ProfilePick::Switch(id),
            Some(MenuRow::CreateNamed(q)) => ProfilePick::Create(q),
            Some(MenuRow::CreateBlank) => ProfilePick::Create(String::new()),
            Some(MenuRow::Incognito) => ProfilePick::Incognito,
            None => return,
        };
        self.pick(pick);
    }

    fn select(&self, index: usize) {
        self.state.selected.set(index);
        for (i, r) in self.state.rows.borrow().iter().enumerate() {
            r.set_background(if i == index { Some(selected_bg()) } else { None });
        }
    }

    fn refill(&self) {
        let items = menu_rows(
            &self.state.profiles.borrow(),
            &self.state.current.borrow(),
            &self.entry.text(),
        );
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        let mut rows = Vec::new();
        let first_action = items.iter().position(|r| matches!(r, MenuRow::CreateBlank));
        for (i, item) in items.iter().enumerate() {
            if Some(i) == first_action {
                let d = gtk::Separator::new(gtk::Orientation::Horizontal);
                d.add_css_class("divider");
                d.set_margin_top(4);
                d.set_margin_bottom(4);
                self.list.append(&d);
            }
            let bin = self.row(item, i);
            self.list.append(&bin);
            rows.push(bin);
        }
        self.state.items.replace(items);
        self.state.rows.replace(rows);
        let n = self.state.rows.borrow().len();
        self.select(self.state.selected.get().min(n.saturating_sub(1)));
    }

    #[expect(
        clippy::too_many_lines,
        reason = "pre-guardrail baseline; split when this function is next changed"
    )]
    fn row(&self, item: &MenuRow, index: usize) -> SquircleBin {
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .margin_start(10)
            .margin_end(6)
            .build();
        match item {
            MenuRow::Profile { color, detail, .. } => {
                row.append(&color_dot(parse_color(color), 10));
                let text = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .hexpand(true)
                    .valign(gtk::Align::Center)
                    .build();
                text.append(&label(&item.title(), "palette-title"));
                text.append(&label(detail, "palette-detail"));
                row.append(&text);
            }
            _ => {
                row.append(&gtk::Image::from_icon_name(match item {
                    MenuRow::Incognito => "view-conceal-symbolic",
                    _ => "list-add-symbolic",
                }));
                let title = label(&item.title(), "palette-title");
                title.set_hexpand(true);
                row.append(&title);
                if matches!(item, MenuRow::Incognito) {
                    row.append(&label("Ctrl+Shift+N", "palette-detail"));
                }
            }
        }
        let button = gtk::Button::builder()
            .child(&row)
            .css_classes(["flat"])
            .height_request(if matches!(item, MenuRow::Profile { .. }) {
                44
            } else {
                34
            })
            .hexpand(true)
            .build();
        let m = self.clone();
        button.connect_clicked(move |_| m.activate(index));
        let overlay = gtk::Overlay::builder()
            .child(&button)
            .css_classes(["profile-row"])
            .build();
        if let MenuRow::Profile { id, current, .. } = item {
            let end = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(2)
                .halign(gtk::Align::End)
                .valign(gtk::Align::Center)
                .margin_end(6)
                .build();
            let edit = gtk::Button::builder()
                .icon_name("document-edit-symbolic")
                .tooltip_text("Editar perfil")
                .css_classes(["flat", "row-action"])
                .build();
            let (m, id) = (self.clone(), id.clone());
            edit.connect_clicked(move |_| m.pick(ProfilePick::Edit(id.clone())));
            end.append(&edit);
            if *current {
                let check = gtk::Image::from_icon_name("object-select-symbolic");
                check.add_css_class("profile-check");
                check.set_margin_end(6);
                end.append(&check);
            }
            overlay.add_overlay(&end);
        }
        let bin = SquircleBin::new(ROW_RADIUS);
        bin.set_child(Some(&overlay));
        let motion = gtk::EventControllerMotion::new();
        let m = self.clone();
        motion.connect_enter(move |_, _, _| {
            if !m.state.keyboard_nav.get() {
                m.select(index);
            }
        });
        bin.add_controller(motion);
        bin
    }
}

fn label(text: &str, class: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .ellipsize(pango::EllipsizeMode::End)
        .max_width_chars(1)
        .css_classes([class])
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{BlockLevel, Profiles};
    use crate::url_input::SearchEngine;

    fn set() -> Profiles {
        let mut p = Profiles::default_set();
        p.create("Trabalho", "#FF9F0A", SearchEngine::Google, BlockLevel::Strict)
            .unwrap();
        p
    }

    #[test]
    fn empty_query_lists_profiles_then_actions() {
        let rows = menu_rows(&set(), "pessoal", "");
        assert_eq!(rows.len(), 4);
        assert!(matches!(&rows[0], MenuRow::Profile { id, current: true, .. } if id == "pessoal"));
        assert!(
            matches!(&rows[1], MenuRow::Profile { id, current: false, detail, .. } if id == "trabalho" && detail == "Google · Rígido")
        );
        assert_eq!(rows[2], MenuRow::CreateBlank);
        assert_eq!(rows[3], MenuRow::Incognito);
    }

    #[test]
    fn query_without_exact_match_offers_quick_create() {
        let rows = menu_rows(&set(), "pessoal", " Faculdade ");
        assert_eq!(rows[0], MenuRow::CreateNamed("Faculdade".into()));
        assert_eq!(rows[1..], [MenuRow::CreateBlank, MenuRow::Incognito]);
        // A partial match still offers creating the typed name.
        let rows = menu_rows(&set(), "pessoal", "trab");
        assert!(matches!(&rows[0], MenuRow::Profile { id, .. } if id == "trabalho"));
        assert_eq!(rows[1], MenuRow::CreateNamed("trab".into()));
    }

    #[test]
    fn exact_match_ignores_case_and_accents() {
        let rows = menu_rows(&set(), "pessoal", "TRABALHO");
        assert!(!rows.iter().any(|r| matches!(r, MenuRow::CreateNamed(_))));
    }

    #[test]
    fn row_labels() {
        assert_eq!(MenuRow::CreateNamed("X".into()).title(), "Criar perfil “X”");
        assert_eq!(MenuRow::CreateBlank.title(), "Criar perfil…");
        assert_eq!(MenuRow::Incognito.title(), "Janela anônima");
    }
}
