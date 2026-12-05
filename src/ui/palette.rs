//! Spotlight-style search (Ctrl+T / Ctrl+L) and command palette (Ctrl+K).
//! The card grows out of the widget that opened it and shrinks back into it on close.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib::subclass::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, pango};

use super::metrics::*;
use super::squircle_bin::SquircleBin;
use crate::commands::CommandId;
use crate::model::TabId;

const CARD_WIDTH: i32 = 620;
const CARD_TOP: i32 = 72;
const LIST_MAX_HEIGHT: i32 = 420;
const OPEN_MS: u32 = 220;
const CLOSE_MS: u32 = 150;
const START_SCALE: f64 = 0.96;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum PaletteMode {
    NewTab,
    EditCurrent,
    Commands,
}

#[derive(Clone, Debug)]
pub enum PalettePick {
    Url(String),
    Tab(TabId),
    Command(CommandId),
}

/// One row the palette shows; `section` starts a new titled group.
pub struct PaletteItem {
    pub title: String,
    pub detail: String,
    pub section: Option<&'static str>,
    pub icon: Option<gdk::Texture>,
    pub pick: PalettePick,
}

type Provider = dyn Fn(PaletteMode, &str) -> Vec<PaletteItem>;
type OnPick = dyn Fn(PaletteMode, PalettePick);

// ---- AnimBin: draws its child scaled/translated/faded by `progress` (0 = at trigger) ----

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct AnimBin {
        pub child: RefCell<Option<gtk::Widget>>,
        pub progress: Cell<f64>,
        /// Offset from the card's center to the trigger's center, in card coordinates.
        pub from: Cell<(f64, f64)>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for AnimBin {
        const NAME: &'static str = "CesarAnimBin";
        type Type = super::AnimBin;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for AnimBin {
        fn dispose(&self) {
            if let Some(c) = self.child.take() {
                c.unparent();
            }
        }
    }

    impl WidgetImpl for AnimBin {
        fn measure(&self, o: gtk::Orientation, for_size: i32) -> (i32, i32, i32, i32) {
            self.child
                .borrow()
                .as_ref()
                .map_or((0, 0, -1, -1), |c| c.measure(o, for_size))
        }
        fn size_allocate(&self, w: i32, h: i32, b: i32) {
            if let Some(c) = self.child.borrow().as_ref() {
                c.allocate(w, h, b, None);
            }
        }
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let p = self.progress.get();
            let (w, h) = (obj.width() as f32, obj.height() as f32);
            let (dx, dy) = self.from.get();
            let scale = (START_SCALE + (1.0 - START_SCALE) * p) as f32;
            snapshot.push_opacity(p);
            snapshot.save();
            snapshot.translate(&graphene::Point::new(
                (dx * (1.0 - p)) as f32 + w / 2.0,
                (dy * (1.0 - p)) as f32 + h / 2.0,
            ));
            snapshot.scale(scale, scale);
            snapshot.translate(&graphene::Point::new(-w / 2.0, -h / 2.0));
            if let Some(c) = self.child.borrow().as_ref() {
                obj.snapshot_child(c, snapshot);
            }
            snapshot.restore();
            snapshot.pop();
        }
    }
}

glib::wrapper! {
    pub struct AnimBin(ObjectSubclass<imp::AnimBin>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl AnimBin {
    pub fn new(child: &impl IsA<gtk::Widget>) -> Self {
        let obj: Self = glib::Object::new();
        child.as_ref().set_parent(&obj);
        obj.imp().child.replace(Some(child.as_ref().clone()));
        obj
    }

    pub fn progress(&self) -> f64 {
        self.imp().progress.get()
    }

    /// 0 = collapsed at the trigger, 1 = fully open.
    pub fn set_progress(&self, p: f64) {
        self.imp().progress.set(p);
        self.queue_draw();
    }

    /// Offset from the card's center to the trigger's center, in card coordinates.
    pub fn set_from(&self, offset: (f64, f64)) {
        self.imp().from.set(offset);
    }
}

// ---- Palette ----

struct State {
    mode: Cell<PaletteMode>,
    items: RefCell<Vec<PaletteItem>>,
    rows: RefCell<Vec<SquircleBin>>,
    selected: Cell<usize>,
    open: Cell<bool>,
    animation: RefCell<Option<adw::TimedAnimation>>,
    /// Last selection change came from the keyboard: rows sliding under a still pointer
    /// must not steal the selection back.
    keyboard_nav: Cell<bool>,
    /// Widget that had focus before opening; it gets focus back on close.
    prev_focus: RefCell<Option<gtk::Widget>>,
}

#[derive(Clone)]
pub struct Palette {
    root: gtk::Box,
    anim: AnimBin,
    entry: gtk::Entry,
    list: gtk::Box,
    scroller: gtk::ScrolledWindow,
    title: gtk::Label,
    state: Rc<State>,
    provider: Rc<Provider>,
    on_pick: Rc<OnPick>,
}

impl Palette {
    pub fn new(
        provider: impl Fn(PaletteMode, &str) -> Vec<PaletteItem> + 'static,
        on_pick: impl Fn(PaletteMode, PalettePick) + 'static,
    ) -> Palette {
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["palette-scrim"])
            .visible(false)
            .build();
        let entry = gtk::Entry::builder()
            .css_classes(["palette-entry"])
            .hexpand(true)
            .build();
        let title = gtk::Label::builder().css_classes(["palette-mode"]).build();
        let head = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(12)
            .margin_start(18)
            .margin_end(18)
            .margin_top(8)
            .margin_bottom(8)
            .build();
        head.append(&title);
        head.append(&entry);
        let list = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_start(8)
            .margin_end(8)
            .margin_top(6)
            .margin_bottom(8)
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(LIST_MAX_HEIGHT)
            .build();
        let hints = gtk::Label::builder()
            .label("↑↓ navegar   ↵ abrir   Esc fechar   Ctrl+K comandos")
            .xalign(0.0)
            .margin_start(18)
            .margin_bottom(10)
            .margin_top(4)
            .css_classes(["palette-hints"])
            .build();
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        column.append(&head);
        column.append(&gtk::Box::builder().css_classes(["divider"]).height_request(1).build());
        column.append(&scroller);
        column.append(&hints);
        let card = SquircleBin::new(POPOVER_RADIUS);
        card.set_background(Some(gdk::RGBA::new(0.15, 0.15, 0.165, 0.98)));
        card.set_border(Some((gdk::RGBA::new(1.0, 1.0, 1.0, 0.10), 1.0)));
        card.set_child(Some(&column));
        let anim = AnimBin::new(&card);
        anim.set_halign(gtk::Align::Center);
        anim.set_valign(gtk::Align::Start);
        anim.set_width_request(CARD_WIDTH);
        anim.set_margin_top(CARD_TOP);
        root.append(&anim);

        let palette = Palette {
            root,
            anim,
            entry,
            list,
            scroller,
            title,
            state: Rc::new(State {
                mode: Cell::new(PaletteMode::NewTab),
                items: RefCell::new(Vec::new()),
                rows: RefCell::new(Vec::new()),
                selected: Cell::new(0),
                open: Cell::new(false),
                animation: RefCell::new(None),
                keyboard_nav: Cell::new(false),
                prev_focus: RefCell::new(None),
            }),
            provider: Rc::new(provider),
            on_pick: Rc::new(on_pick),
        };
        palette.wire();
        palette
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn is_open(&self) -> bool {
        self.state.open.get()
    }

    fn wire(&self) {
        let p = self.clone();
        self.entry.connect_changed(move |_| p.refill());
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let p = self.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if !p.state.open.get() {
                return glib::Propagation::Stop; // closing: ignore late keys
            }
            match key {
                gdk::Key::Escape => p.close(),
                gdk::Key::Down => {
                    p.state.keyboard_nav.set(true);
                    p.select(p.state.selected.get() + 1);
                }
                gdk::Key::Up => {
                    p.state.keyboard_nav.set(true);
                    p.select(p.state.selected.get().saturating_sub(1));
                }
                gdk::Key::Return | gdk::Key::KP_Enter => p.activate(p.state.selected.get()),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        self.entry.add_controller(keys);
        // Click on the dimmed area closes.
        let click = gtk::GestureClick::new();
        let p = self.clone();
        click.connect_pressed(move |g, _, x, y| {
            let inside = p
                .anim
                .compute_bounds(&p.root)
                .is_some_and(|b| b.contains_point(&graphene::Point::new(x as f32, y as f32)));
            if !inside {
                g.set_state(gtk::EventSequenceState::Claimed);
                p.close();
            }
        });
        self.root.add_controller(click);
        // Real pointer movement hands selection back to the mouse.
        let moved = gtk::EventControllerMotion::new();
        let p = self.clone();
        moved.connect_motion(move |_, _, _| p.state.keyboard_nav.set(false));
        self.root.add_controller(moved);
    }

    /// Opens (or switches the mode of) the palette, growing from `from`.
    pub fn open(&self, mode: PaletteMode, initial: &str, from: Option<&gtk::Widget>) {
        let was_open = self.state.open.replace(true);
        if !was_open {
            let focus = self.root.root().and_then(|r| gtk::prelude::RootExt::focus(&r));
            self.state.prev_focus.replace(focus);
            self.root.set_can_target(true);
        }
        self.state.mode.set(mode);
        self.title.set_label(match mode {
            PaletteMode::Commands => "Comandos",
            _ => "Buscar",
        });
        self.entry.set_placeholder_text(Some(match mode {
            PaletteMode::Commands => "Digite um comando…",
            _ => "Buscar ou digitar endereço",
        }));
        self.entry.set_text(initial);
        self.refill();
        self.root.set_visible(true);
        self.entry.grab_focus();
        self.entry.select_region(0, -1);
        if was_open {
            return;
        }
        let offset = from
            .and_then(|f| {
                let fc = f.compute_point(
                    &self.root,
                    &graphene::Point::new(f.width() as f32 / 2.0, f.height() as f32 / 2.0),
                )?;
                let cx = (self.root.width() as f32) / 2.0;
                let cy = CARD_TOP as f32 + self.anim.height().max(120) as f32 / 2.0;
                Some((f64::from(fc.x() - cx), f64::from(fc.y() - cy)))
            })
            .unwrap_or((0.0, -24.0));
        self.anim.imp().from.set(offset);
        self.animate(1.0, OPEN_MS, adw::Easing::EaseOutCubic, false);
    }

    pub fn close(&self) {
        if !self.state.open.replace(false) {
            return;
        }
        self.root.set_can_target(false);
        if let Some(w) = self.state.prev_focus.take() {
            w.grab_focus();
        }
        self.animate(0.0, CLOSE_MS, adw::Easing::EaseInCubic, true);
    }

    fn animate(&self, to: f64, ms: u32, easing: adw::Easing, hide_at_end: bool) {
        if let Some(old) = self.state.animation.take() {
            old.pause();
        }
        let anim_bin = self.anim.downgrade();
        let target = adw::CallbackAnimationTarget::new(move |v| {
            if let Some(a) = anim_bin.upgrade() {
                a.imp().progress.set(v);
                a.queue_draw();
            }
        });
        let from = self.anim.imp().progress.get();
        let a = adw::TimedAnimation::new(&self.anim, from, to, ms, target);
        a.set_easing(easing);
        if hide_at_end {
            let root = self.root.downgrade();
            let state = self.state.clone();
            a.connect_done(move |_| {
                if !state.open.get()
                    && let Some(r) = root.upgrade()
                {
                    r.set_visible(false);
                }
            });
        }
        a.play();
        self.state.animation.replace(Some(a));
    }

    fn refill(&self) {
        let items = (self.provider)(self.state.mode.get(), &self.entry.text());
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        let mut rows = Vec::new();
        for (i, item) in items.iter().enumerate() {
            if let Some(section) = item.section {
                self.list.append(
                    &gtk::Label::builder()
                        .label(section)
                        .xalign(0.0)
                        .margin_start(12)
                        .margin_top(8)
                        .margin_bottom(2)
                        .css_classes(["palette-section"])
                        .build(),
                );
            }
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(12)
                .margin_start(12)
                .margin_end(12)
                .build();
            if let Some(tex) = &item.icon {
                let img = gtk::Image::from_paintable(Some(tex));
                img.set_pixel_size(18);
                row.append(&img);
            } else {
                row.append(&gtk::Image::from_icon_name(match item.pick {
                    PalettePick::Command(_) => "cesar-search",
                    _ => "cesar-search",
                }));
            }
            row.append(
                &gtk::Label::builder()
                    .label(&item.title)
                    .xalign(0.0)
                    .hexpand(true)
                    .ellipsize(pango::EllipsizeMode::End)
                    .max_width_chars(1)
                    .css_classes(["palette-title"])
                    .build(),
            );
            row.append(
                &gtk::Label::builder()
                    .label(&item.detail)
                    .css_classes(["palette-detail"])
                    .build(),
            );
            let button = gtk::Button::builder()
                .child(&row)
                .css_classes(["flat"])
                .height_request(40)
                .build();
            let p = self.clone();
            button.connect_clicked(move |_| p.activate(i));
            let bin = SquircleBin::new(ROW_RADIUS);
            bin.set_child(Some(&button));
            let motion = gtk::EventControllerMotion::new();
            let p = self.clone();
            motion.connect_enter(move |_, _, _| {
                if !p.state.keyboard_nav.get() {
                    p.select(i);
                }
            });
            bin.add_controller(motion);
            self.list.append(&bin);
            rows.push(bin);
        }
        if items.is_empty() {
            self.list.append(
                &gtk::Label::builder()
                    .label("Nada encontrado")
                    .margin_top(18)
                    .margin_bottom(18)
                    .css_classes(["palette-detail"])
                    .build(),
            );
        }
        self.state.rows.replace(rows);
        self.state.items.replace(items);
        self.select(0);
    }

    fn select(&self, index: usize) {
        let rows = self.state.rows.borrow();
        if rows.is_empty() {
            return;
        }
        let index = index.min(rows.len() - 1);
        self.state.selected.set(index);
        for (i, r) in rows.iter().enumerate() {
            r.set_background(if i == index { Some(selected_bg()) } else { None });
        }
        // Keep the selected row visible when the list scrolls.
        if let Some(bounds) = rows[index].compute_bounds(&self.list) {
            let adj = self.scroller.vadjustment();
            let (top, bottom) = (f64::from(bounds.y()), f64::from(bounds.y() + bounds.height()));
            if top < adj.value() {
                adj.set_value(top);
            } else if bottom > adj.value() + adj.page_size() {
                adj.set_value(bottom - adj.page_size());
            }
        }
    }

    fn activate(&self, index: usize) {
        if !self.state.open.get() {
            return; // already closing: a double click or second Enter must not pick twice
        }
        let pick = self.state.items.borrow().get(index).map(|i| i.pick.clone());
        let Some(pick) = pick else { return };
        let mode = self.state.mode.get();
        self.close();
        (self.on_pick)(mode, pick);
    }
}
