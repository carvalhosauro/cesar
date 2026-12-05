//! "Novo perfil" / "Editar perfil" dialog. Grows from the profile button and shrinks back
//! into it; deleting needs two clicks.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, glib, graphene};

use super::metrics::*;
use super::palette::AnimBin;
use super::profile_menu::{color_dot, parse_color};
use super::squircle_bin::SquircleBin;
use crate::profiles::{BlockLevel, COLORS, Profile};
use crate::url_input::SearchEngine;

const CARD_WIDTH: i32 = 380;
const OPEN_MS: u32 = 220;
const CLOSE_MS: u32 = 150;
const AVATAR_SIZE: i32 = 56;
const SWATCH_SIZE: i32 = 30;
/// The armed "Clique de novo para apagar" state falls back after this long.
const DELETE_ARM_SECONDS: u32 = 4;
const ENGINES: [SearchEngine; 3] = [SearchEngine::DuckDuckGo, SearchEngine::Google, SearchEngine::Kagi];
const BLOCKS: [BlockLevel; 3] = [BlockLevel::Standard, BlockLevel::Strict, BlockLevel::Off];

#[derive(Clone, Debug, PartialEq)]
pub struct FormValues {
    pub name: String,
    pub color: String,
    pub engine: SearchEngine,
    pub block: BlockLevel,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FormResult {
    Create(FormValues),
    Save(String, FormValues),
    Delete(String),
}

struct State {
    /// `Some(id)` while editing.
    editing: RefCell<Option<String>>,
    color: RefCell<String>,
    engine: Cell<SearchEngine>,
    block: Cell<BlockLevel>,
    open: Cell<bool>,
    delete_armed: Cell<bool>,
    delete_timer: RefCell<Option<glib::SourceId>>,
    animation: RefCell<Option<adw::TimedAnimation>>,
    prev_focus: RefCell<Option<gtk::Widget>>,
    /// Everything under the dialog; unfocusable while it is open so Tab stays inside.
    backdrop: RefCell<Option<gtk::Widget>>,
}

#[derive(Clone)]
pub struct ProfileForm {
    root: gtk::Box,
    anim: AnimBin,
    title: gtk::Label,
    avatar: SquircleBin,
    avatar_letter: gtk::Label,
    name: gtk::Entry,
    swatches: Rc<Vec<(String, SquircleBin)>>,
    engines: Rc<Vec<gtk::ToggleButton>>,
    blocks: Rc<Vec<gtk::ToggleButton>>,
    submit: gtk::Button,
    delete: gtk::Button,
    state: Rc<State>,
    on_done: Rc<dyn Fn(FormResult)>,
}

fn caption(text: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .css_classes(["form-caption"])
        .build()
}

/// Linked toggle buttons acting as one segmented control.
fn segmented(labels: &[&str]) -> (gtk::Box, Vec<gtk::ToggleButton>) {
    let bx = gtk::Box::builder()
        .orientation(gtk::Orientation::Horizontal)
        .css_classes(["linked", "segmented"])
        .homogeneous(true)
        .build();
    let mut buttons: Vec<gtk::ToggleButton> = Vec::new();
    for l in labels {
        let b = gtk::ToggleButton::with_label(l);
        if let Some(first) = buttons.first() {
            b.set_group(Some(first));
        }
        bx.append(&b);
        buttons.push(b);
    }
    (bx, buttons)
}

impl ProfileForm {
    #[expect(
        clippy::too_many_lines,
        reason = "pre-guardrail baseline; split when this function is next changed"
    )]
    pub fn new(on_done: impl Fn(FormResult) + 'static) -> ProfileForm {
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .css_classes(["palette-scrim"])
            .visible(false)
            .can_target(false)
            .build();
        let col = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(14)
            .margin_start(20)
            .margin_end(20)
            .margin_top(20)
            .margin_bottom(18)
            .build();
        let title = gtk::Label::builder().xalign(0.0).css_classes(["history-title"]).build();
        col.append(&title);

        let avatar = SquircleBin::new(f64::from(AVATAR_SIZE) / 2.0);
        avatar.set_size_request(AVATAR_SIZE, AVATAR_SIZE);
        avatar.set_halign(gtk::Align::Center);
        let avatar_letter = gtk::Label::builder().css_classes(["avatar-letter"]).build();
        avatar.set_child(Some(&avatar_letter));
        col.append(&avatar);

        col.append(&caption("Nome"));
        let name = gtk::Entry::builder().hexpand(true).build();
        col.append(&name);

        col.append(&caption("Cor"));
        let colors_box = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .build();
        let mut swatches = Vec::new();
        for (hex, label) in COLORS {
            let ring = SquircleBin::new(f64::from(SWATCH_SIZE) / 2.0);
            ring.set_size_request(SWATCH_SIZE, SWATCH_SIZE);
            ring.set_child(Some(&color_dot(parse_color(hex), 20)));
            let b = gtk::Button::builder()
                .child(&ring)
                .css_classes(["flat", "swatch"])
                .tooltip_text(label)
                .build();
            colors_box.append(&b);
            swatches.push((hex.to_string(), ring, b));
        }
        col.append(&colors_box);

        col.append(&caption("Busca padrão"));
        let (engine_box, engines) = segmented(&ENGINES.map(SearchEngine::label));
        col.append(&engine_box);
        col.append(&caption("Bloqueio de anúncios"));
        let (block_box, blocks) = segmented(&BLOCKS.map(BlockLevel::label));
        col.append(&block_box);

        let actions = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .margin_top(6)
            .build();
        let delete = gtk::Button::builder()
            .label("Apagar perfil")
            .css_classes(["flat", "danger-link"])
            .build();
        actions.append(&delete);
        actions.append(&gtk::Box::builder().hexpand(true).build());
        let cancel = gtk::Button::with_label("Cancelar");
        actions.append(&cancel);
        let submit = gtk::Button::builder().css_classes(["suggested-action"]).build();
        actions.append(&submit);
        col.append(&actions);

        let card = SquircleBin::new(DIALOG_RADIUS);
        card.set_background(Some(gdk::RGBA::new(0.15, 0.15, 0.165, 0.98)));
        card.set_border(Some((gdk::RGBA::new(1.0, 1.0, 1.0, 0.10), 1.0)));
        card.set_child(Some(&col));
        card.set_width_request(CARD_WIDTH);
        let anim = AnimBin::new(&card);
        anim.set_halign(gtk::Align::Center);
        anim.set_valign(gtk::Align::Center);
        anim.set_vexpand(true);
        root.append(&anim);

        let form = ProfileForm {
            root,
            anim,
            title,
            avatar,
            avatar_letter,
            name,
            swatches: Rc::new(swatches.iter().map(|(h, r, _)| (h.clone(), r.clone())).collect()),
            engines: Rc::new(engines),
            blocks: Rc::new(blocks),
            submit,
            delete,
            state: Rc::new(State {
                editing: RefCell::new(None),
                color: RefCell::new(COLORS[0].0.into()),
                engine: Cell::new(SearchEngine::DuckDuckGo),
                block: Cell::new(BlockLevel::Standard),
                open: Cell::new(false),
                delete_armed: Cell::new(false),
                delete_timer: RefCell::new(None),
                animation: RefCell::new(None),
                prev_focus: RefCell::new(None),
                backdrop: RefCell::new(None),
            }),
            on_done: Rc::new(on_done),
        };
        for (hex, _, button) in swatches {
            let f = form.clone();
            button.connect_clicked(move |_| f.set_color(&hex));
        }
        form.wire(&cancel);
        form
    }

    /// The window content under the dialog (focus is kept out of it while open).
    pub fn set_backdrop(&self, w: &impl IsA<gtk::Widget>) {
        self.state.backdrop.replace(Some(w.as_ref().clone()));
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn is_open(&self) -> bool {
        self.state.open.get()
    }

    fn wire(&self, cancel: &gtk::Button) {
        let f = self.clone();
        self.name.connect_changed(move |_| f.sync());
        let f = self.clone();
        self.name.connect_activate(move |_| f.submit());
        let f = self.clone();
        self.submit.connect_clicked(move |_| f.submit());
        let f = self.clone();
        cancel.connect_clicked(move |_| f.close());
        let f = self.clone();
        self.delete.connect_clicked(move |_| f.delete_clicked());
        for (i, b) in self.engines.iter().enumerate() {
            let f = self.clone();
            b.connect_toggled(move |b| {
                if b.is_active() {
                    f.state.engine.set(ENGINES[i]);
                }
            });
        }
        for (i, b) in self.blocks.iter().enumerate() {
            let f = self.clone();
            b.connect_toggled(move |b| {
                if b.is_active() {
                    f.state.block.set(BLOCKS[i]);
                }
            });
        }
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let f = self.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape && f.state.open.get() {
                f.close();
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        self.root.add_controller(keys);
        let click = gtk::GestureClick::new();
        let f = self.clone();
        click.connect_pressed(move |g, _, x, y| {
            let inside = f
                .anim
                .compute_bounds(&f.root)
                .is_some_and(|b| b.contains_point(&graphene::Point::new(x as f32, y as f32)));
            if !inside {
                g.set_state(gtk::EventSequenceState::Claimed);
                f.close();
            }
        });
        self.root.add_controller(click);
    }

    /// Opens an empty "Novo perfil" form with `name` filled in.
    pub fn open_create(&self, name: &str, from: &gtk::Widget) {
        self.state.editing.replace(None);
        self.title.set_label("Novo perfil");
        self.submit.set_label("Criar perfil");
        self.delete.set_visible(false);
        self.fill(name, COLORS[0].0, SearchEngine::DuckDuckGo, BlockLevel::Standard);
        self.show(from);
    }

    /// Opens "Editar perfil" for `p`; `can_delete` is false for the only profile.
    pub fn open_edit(&self, p: &Profile, can_delete: bool, from: &gtk::Widget) {
        self.state.editing.replace(Some(p.id.clone()));
        self.title.set_label("Editar perfil");
        self.submit.set_label("Salvar");
        self.delete.set_visible(true);
        self.delete.set_sensitive(can_delete);
        self.delete
            .set_tooltip_text((!can_delete).then_some("O último perfil não pode ser apagado"));
        self.fill(&p.name, &p.color, p.engine, p.block);
        self.show(from);
    }

    fn fill(&self, name: &str, color: &str, engine: SearchEngine, block: BlockLevel) {
        self.disarm_delete();
        self.name.set_text(name);
        self.set_color(color);
        if let Some(i) = ENGINES.iter().position(|e| *e == engine) {
            self.engines[i].set_active(true);
        }
        if let Some(i) = BLOCKS.iter().position(|b| *b == block) {
            self.blocks[i].set_active(true);
        }
        self.state.engine.set(engine);
        self.state.block.set(block);
        self.sync();
    }

    fn set_color(&self, hex: &str) {
        self.state.color.replace(hex.to_string());
        for (h, ring) in self.swatches.iter() {
            ring.set_border((h == hex).then(|| (gdk::RGBA::new(1.0, 1.0, 1.0, 0.9), 2.0)));
        }
        self.avatar.set_background(Some(parse_color(hex)));
    }

    /// Avatar initial and the submit button follow the name.
    fn sync(&self) {
        let text = self.name.text();
        let initial = text
            .trim()
            .chars()
            .next()
            .map_or_default(|c| c.to_uppercase().to_string());
        self.avatar_letter.set_label(&initial);
        self.submit.set_sensitive(!text.trim().is_empty());
    }

    fn values(&self) -> FormValues {
        FormValues {
            name: self.name.text().trim().to_string(),
            color: self.state.color.borrow().clone(),
            engine: self.state.engine.get(),
            block: self.state.block.get(),
        }
    }

    fn submit(&self) {
        let v = self.values();
        if v.name.is_empty() || !self.state.open.get() {
            return;
        }
        let result = match self.state.editing.borrow().clone() {
            Some(id) => FormResult::Save(id, v),
            None => FormResult::Create(v),
        };
        self.close();
        (self.on_done)(result);
    }

    fn delete_clicked(&self) {
        let Some(id) = self.state.editing.borrow().clone() else {
            return;
        };
        if !self.state.delete_armed.get() {
            self.state.delete_armed.set(true);
            self.delete.set_label("Clique de novo para apagar");
            let f = self.clone();
            let timer = glib::timeout_add_seconds_local_once(DELETE_ARM_SECONDS, move || {
                f.state.delete_timer.take();
                f.disarm_delete();
            });
            self.state.delete_timer.replace(Some(timer));
            return;
        }
        self.close();
        (self.on_done)(FormResult::Delete(id));
    }

    fn disarm_delete(&self) {
        if let Some(t) = self.state.delete_timer.take() {
            t.remove();
        }
        self.state.delete_armed.set(false);
        self.delete.set_label("Apagar perfil");
    }

    fn show(&self, from: &gtk::Widget) {
        if self.state.open.replace(true) {
            return;
        }
        let focus = self.root.root().and_then(|r| gtk::prelude::RootExt::focus(&r));
        self.state.prev_focus.replace(focus);
        self.root.set_can_target(true);
        self.root.set_visible(true);
        if let Some(b) = self.state.backdrop.borrow().as_ref() {
            b.set_can_focus(false);
        }
        let offset = from
            .compute_point(
                &self.root,
                &graphene::Point::new(from.width() as f32 / 2.0, from.height() as f32 / 2.0),
            )
            .map_or((0.0, 24.0), |p| {
                (
                    f64::from(p.x() - self.root.width() as f32 / 2.0),
                    f64::from(p.y() - self.root.height() as f32 / 2.0),
                )
            });
        self.anim.set_from(offset);
        self.anim.set_progress(0.0);
        self.name.grab_focus();
        self.animate(1.0, OPEN_MS, adw::Easing::EaseOutCubic);
    }

    pub fn close(&self) {
        if !self.state.open.replace(false) {
            return;
        }
        self.disarm_delete();
        self.root.set_can_target(false);
        if let Some(b) = self.state.backdrop.borrow().as_ref() {
            b.set_can_focus(true);
        }
        if let Some(w) = self.state.prev_focus.take() {
            w.grab_focus();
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
}
