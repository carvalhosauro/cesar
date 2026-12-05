//! The strip over the agent window's page: "Claude está navegando nesta aba" + Parar,
//! "Agente parado" + Permitir de novo, or a question with Permitir / Negar.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use gtk::gdk;

use super::metrics::*;
use super::squircle_bin::SquircleBin;

type Answer = Box<dyn FnOnce(bool)>;

struct State {
    stopped: Cell<bool>,
    /// The open question's callback (Permitir = true).
    pending: RefCell<Option<Answer>>,
    /// Id of the open question (timeouts only close their own).
    question: Cell<u64>,
    on_stop: RefCell<Vec<Box<dyn Fn()>>>,
    on_question: RefCell<Vec<Box<dyn Fn()>>>,
}

#[derive(Clone)]
pub struct AgentBar {
    root: gtk::Revealer,
    label: gtk::Label,
    allow: gtk::Button,
    main: gtk::Button,
    state: Rc<State>,
}

pub const AGENT_PURPLE: &str = "#A970FF";

impl AgentBar {
    pub fn new() -> AgentBar {
        let label = gtk::Label::builder().css_classes(["agent-bar-text"]).build();
        let allow = gtk::Button::builder()
            .label("Permitir")
            .css_classes(["suggested-action", "agent-bar-button"])
            .visible(false)
            .build();
        let main = gtk::Button::builder().css_classes(["agent-bar-button"]).build();
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .margin_start(14)
            .margin_end(6)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        let dot = super::profile_menu::color_dot(super::profile_menu::parse_color(AGENT_PURPLE), 8);
        row.append(&dot);
        row.append(&label);
        row.append(&allow);
        row.append(&main);
        let card = SquircleBin::new(POPOVER_RADIUS);
        card.set_background(Some(gdk::RGBA::new(0.13, 0.10, 0.17, 0.96)));
        card.set_border(Some((super::profile_menu::parse_color(AGENT_PURPLE), 1.0)));
        card.set_child(Some(&row));
        let root = gtk::Revealer::builder()
            .child(&card)
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .transition_duration(220)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Start)
            .margin_top(10)
            .reveal_child(false)
            .build();
        let bar = AgentBar {
            root,
            label,
            allow,
            main,
            state: Rc::new(State {
                stopped: Cell::new(false),
                pending: RefCell::new(None),
                question: Cell::new(0),
                on_stop: RefCell::new(Vec::new()),
                on_question: RefCell::new(Vec::new()),
            }),
        };
        let b = bar.clone();
        bar.allow.connect_clicked(move |_| b.answer(true));
        let b = bar.clone();
        bar.main.connect_clicked(move |_| {
            if b.state.pending.borrow().is_some() {
                b.answer(false);
            } else if b.state.stopped.get() {
                b.resume();
            } else {
                b.stop();
            }
        });
        bar.show_running();
        bar
    }

    pub fn widget(&self) -> &gtk::Revealer {
        &self.root
    }

    /// Text of the open question, if any.
    pub fn question_text(&self) -> Option<String> {
        self.has_question().then(|| self.label.text().to_string())
    }

    pub fn has_question(&self) -> bool {
        self.state.pending.borrow().is_some()
    }

    /// Runs whenever a question opens or closes (the window shows/hides the strip).
    pub fn connect_question_changed(&self, f: impl Fn() + 'static) {
        self.state.on_question.borrow_mut().push(Box::new(f));
    }

    fn question_changed(&self) {
        for f in self.state.on_question.borrow().iter() {
            f();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.state.stopped.get()
    }

    /// Runs when the user presses Parar (in-flight tool calls end with an error).
    pub fn connect_stop(&self, f: impl Fn() + 'static) {
        self.state.on_stop.borrow_mut().push(Box::new(f));
    }

    fn show_running(&self) {
        self.label.set_label("Claude está navegando nesta aba");
        self.allow.set_visible(false);
        self.main.set_label("Parar");
        self.main.remove_css_class("suggested-action");
    }

    pub fn stop(&self) {
        if self.state.stopped.replace(true) {
            return;
        }
        if let Some(cb) = self.state.pending.take() {
            cb(false);
            self.question_changed();
        }
        // Drained: each waiting call registered itself once.
        let waiting = self.state.on_stop.take();
        for f in waiting {
            f();
        }
        self.label.set_label("Agente parado");
        self.allow.set_visible(false);
        self.main.set_label("Permitir de novo");
    }

    pub fn resume(&self) {
        self.state.stopped.set(false);
        self.show_running();
    }

    /// Asks the user; `cb(true)` on Permitir, `cb(false)` on Negar, Parar or a newer
    /// question. The caller handles the timeout with `cancel_question`.
    pub fn ask(&self, text: &str, cb: impl FnOnce(bool) + 'static) -> u64 {
        // Stopped: nothing is asked. A question already open keeps the strip — the new
        // one is denied rather than swapping the text under the user's cursor.
        if self.state.stopped.get() || self.state.pending.borrow().is_some() {
            cb(false);
            return 0;
        }
        self.state.pending.replace(Some(Box::new(cb)));
        let id = self.state.question.get() + 1;
        self.state.question.set(id);
        self.label.set_label(text);
        self.allow.set_visible(true);
        self.main.set_label("Negar");
        self.question_changed();
        id
    }

    /// Ends question `id` as denied (timeout) if it is still the open one.
    pub fn cancel_question(&self, id: u64) {
        if self.state.question.get() == id && self.state.pending.borrow().is_some() {
            self.answer(false);
        }
    }

    fn answer(&self, yes: bool) {
        let cb = self.state.pending.take();
        if !self.state.stopped.get() {
            self.show_running();
        }
        self.question_changed();
        if let Some(cb) = cb {
            cb(yes);
        }
    }
}

impl Default for AgentBar {
    fn default() -> Self {
        Self::new()
    }
}
