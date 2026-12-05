//! History panel (Ctrl+Y): slides in from the right over the page, grouped by day, with
//! search and an inline-confirmed "clear history".

use std::rc::Rc;

use gtk::prelude::*;
use gtk::{gdk, glib, pango};

use super::metrics::*;
use super::squircle_bin::SquircleBin;
use crate::store::HistoryEntry;

const PANEL_WIDTH: i32 = 360;
const OPEN_MS: u32 = 220;
const CLOSE_MS: u32 = 150;
const HOUR: i64 = 60 * 60;

type Provider = dyn Fn(&str) -> Vec<HistoryEntry>;

#[derive(Clone)]
pub struct HistoryPanel {
    revealer: gtk::Revealer,
    search: gtk::SearchEntry,
    list: gtk::Box,
    footer: gtk::Stack,
    provider: Rc<Provider>,
    on_open: Rc<dyn Fn(String)>,
    on_clear: Rc<dyn Fn(Option<i64>)>,
    /// Rows shown (row widget, url) and the keyboard-selected one.
    rows: Rc<std::cell::RefCell<Vec<(SquircleBin, String)>>>,
    selected: Rc<std::cell::Cell<Option<usize>>>,
    prev_focus: Rc<std::cell::RefCell<Option<gtk::Widget>>>,
}

fn now() -> i64 {
    glib::DateTime::now_local().map_or(0, |d| d.to_unix())
}

fn start_of_today() -> i64 {
    glib::DateTime::now_local()
        .ok()
        .and_then(|d| glib::DateTime::from_local(d.year(), d.month(), d.day_of_month(), 0, 0, 0.0).ok())
        .map_or(0, |d| d.to_unix())
}

/// "Hoje", "Ontem" or dd/MM for the day of `at`.
fn day_label(at: i64) -> String {
    let today = start_of_today();
    if at >= today {
        "Hoje".into()
    } else if at >= today - 24 * HOUR {
        "Ontem".into()
    } else {
        glib::DateTime::from_unix_local(at)
            .ok()
            .and_then(|d| d.format("%d/%m").ok())
            .map_or_else(String::new, |s| s.to_string())
    }
}

impl HistoryPanel {
    #[expect(
        clippy::too_many_lines,
        reason = "pre-guardrail baseline; split when this function is next changed"
    )]
    pub fn new(
        provider: impl Fn(&str) -> Vec<HistoryEntry> + 'static,
        on_open: impl Fn(String) + 'static,
        on_clear: impl Fn(Option<i64>) + 'static,
    ) -> HistoryPanel {
        let title = gtk::Label::builder()
            .label("Histórico")
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["history-title"])
            .build();
        let close = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text("Fechar · Esc")
            .css_classes(["flat", "icon-button"])
            .build();
        let head = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .margin_start(16)
            .margin_end(8)
            .margin_top(10)
            .build();
        head.append(&title);
        head.append(&close);
        let search = gtk::SearchEntry::builder()
            .placeholder_text("Buscar no histórico")
            .margin_start(12)
            .margin_end(12)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        let list = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_start(8)
            .margin_end(8)
            .build();
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();

        let ask = gtk::Button::builder()
            .label("Limpar histórico…")
            .css_classes(["flat", "danger-link"])
            .halign(gtk::Align::Start)
            .build();
        let choices = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .build();
        choices.append(
            &gtk::Label::builder()
                .label("Apagar:")
                .css_classes(["muted-action"])
                .build(),
        );
        let footer = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(CLOSE_MS)
            .margin_start(12)
            .margin_end(12)
            .margin_top(8)
            .margin_bottom(10)
            .build();
        footer.add_named(&ask, Some("ask"));
        footer.add_named(&choices, Some("choices"));

        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        column.append(&head);
        column.append(&search);
        column.append(&scroller);
        column.append(&gtk::Box::builder().css_classes(["divider"]).height_request(1).build());
        column.append(&footer);
        let card = SquircleBin::new(POPOVER_RADIUS);
        card.set_background(Some(gdk::RGBA::new(0.12, 0.12, 0.135, 0.98)));
        card.set_border(Some((gdk::RGBA::new(1.0, 1.0, 1.0, 0.10), 1.0)));
        card.set_child(Some(&column));
        card.set_width_request(PANEL_WIDTH);
        let revealer = gtk::Revealer::builder()
            .child(&card)
            .transition_type(gtk::RevealerTransitionType::SlideLeft)
            .transition_duration(OPEN_MS)
            .halign(gtk::Align::End)
            .valign(gtk::Align::Fill)
            .margin_top(8)
            .margin_bottom(8)
            .margin_end(8)
            .visible(false)
            .build();

        let panel = HistoryPanel {
            revealer,
            search,
            list,
            footer,
            provider: Rc::new(provider),
            on_open: Rc::new(on_open),
            on_clear: Rc::new(on_clear),
            rows: Rc::new(std::cell::RefCell::new(Vec::new())),
            selected: Rc::new(std::cell::Cell::new(None)),
            prev_focus: Rc::new(std::cell::RefCell::new(None)),
        };
        // Keyboard: Esc closes from anywhere in the panel; ↑↓ move through the rows; Enter opens.
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let p = panel.clone();
        keys.connect_key_pressed(move |_, key, _, _| {
            let count = p.rows.borrow().len();
            match key {
                gdk::Key::Escape => p.hide(),
                gdk::Key::Down if count > 0 => p.select(p.selected.get().map_or(0, |i| (i + 1).min(count - 1))),
                gdk::Key::Up if count > 0 => p.select(p.selected.get().map_or(0, |i| i.saturating_sub(1))),
                gdk::Key::Return | gdk::Key::KP_Enter => {
                    let url = p
                        .selected
                        .get()
                        .and_then(|i| p.rows.borrow().get(i).map(|(_, u)| u.clone()));
                    match url {
                        Some(u) => (p.on_open)(u),
                        None => return glib::Propagation::Proceed,
                    }
                }
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        panel.revealer.add_controller(keys);
        for (label, since, class) in [
            ("Última hora", 1, "flat"),
            ("Hoje", 2, "flat"),
            ("Tudo", 3, "danger-link"),
        ] {
            let b = gtk::Button::builder().label(label).css_classes(["flat", class]).build();
            let p = panel.clone();
            b.connect_clicked(move |_| {
                let when = match since {
                    1 => Some(now() - HOUR),
                    2 => Some(start_of_today()),
                    _ => None,
                };
                (p.on_clear)(when);
                p.footer.set_visible_child_name("ask");
                p.refresh();
            });
            choices.append(&b);
        }
        let cancel = gtk::Button::builder().label("Cancelar").css_classes(["flat"]).build();
        let p = panel.clone();
        cancel.connect_clicked(move |_| p.footer.set_visible_child_name("ask"));
        choices.append(&cancel);
        let p = panel.clone();
        ask.connect_clicked(move |_| p.footer.set_visible_child_name("choices"));
        let p = panel.clone();
        close.connect_clicked(move |_| p.hide());
        let p = panel.clone();
        panel.search.connect_search_changed(move |_| p.refresh());
        let p = panel.clone();
        panel.search.connect_stop_search(move |_| p.hide());
        panel
    }

    pub fn widget(&self) -> &gtk::Revealer {
        &self.revealer
    }

    pub fn is_open(&self) -> bool {
        self.revealer.reveals_child()
    }

    pub fn show(&self) {
        let focus = self.revealer.root().and_then(|r| gtk::prelude::RootExt::focus(&r));
        self.prev_focus.replace(focus);
        self.search.set_text("");
        self.footer.set_visible_child_name("ask");
        self.refresh();
        self.revealer.set_visible(true);
        self.revealer.set_transition_duration(OPEN_MS);
        self.revealer.set_reveal_child(true);
        self.search.grab_focus();
    }

    pub fn hide(&self) {
        self.revealer.set_transition_duration(CLOSE_MS);
        self.revealer.set_reveal_child(false);
        if let Some(w) = self.prev_focus.take() {
            w.grab_focus();
        }
    }

    fn select(&self, index: usize) {
        self.selected.set(Some(index));
        for (i, (row, _)) in self.rows.borrow().iter().enumerate() {
            row.set_background(if i == index { Some(selected_bg()) } else { None });
        }
    }

    #[expect(
        clippy::too_many_lines,
        reason = "pre-guardrail baseline; split when this function is next changed"
    )]
    pub fn refresh(&self) {
        let entries = (self.provider)(self.search.text().trim());
        while let Some(c) = self.list.first_child() {
            self.list.remove(&c);
        }
        self.rows.borrow_mut().clear();
        self.selected.set(None);
        if entries.is_empty() {
            self.list.append(
                &gtk::Label::builder()
                    .label("Nenhuma página no histórico")
                    .margin_top(32)
                    .css_classes(["muted-action"])
                    .build(),
            );
            return;
        }
        let mut last_day = String::new();
        for e in entries {
            let day = day_label(e.visited_at);
            if day != last_day {
                self.list.append(
                    &gtk::Label::builder()
                        .label(&day)
                        .xalign(0.0)
                        .margin_start(8)
                        .margin_top(10)
                        .margin_bottom(2)
                        .css_classes(["palette-section"])
                        .build(),
                );
                last_day = day;
            }
            let time = glib::DateTime::from_unix_local(e.visited_at)
                .ok()
                .and_then(|d| d.format("%H:%M").ok())
                .map_or_else(String::new, |s| s.to_string());
            let host = url::Url::parse(&e.url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_default();
            let title = if e.title.trim().is_empty() {
                e.url.clone()
            } else {
                e.title.clone()
            };
            let texts = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .hexpand(true)
                .build();
            texts.append(
                &gtk::Label::builder()
                    .label(&title)
                    .xalign(0.0)
                    .ellipsize(pango::EllipsizeMode::End)
                    .max_width_chars(1)
                    .css_classes(["palette-title"])
                    .build(),
            );
            texts.append(
                &gtk::Label::builder()
                    .label(&host)
                    .xalign(0.0)
                    .ellipsize(pango::EllipsizeMode::End)
                    .max_width_chars(1)
                    .css_classes(["palette-detail"])
                    .build(),
            );
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(10)
                .margin_start(8)
                .margin_end(8)
                .build();
            row.append(
                &gtk::Label::builder()
                    .label(&time)
                    .width_chars(5)
                    .css_classes(["count"])
                    .build(),
            );
            row.append(&texts);
            let button = gtk::Button::builder()
                .child(&row)
                .css_classes(["flat"])
                .height_request(44)
                .build();
            let p = self.clone();
            let url = e.url.clone();
            button.connect_clicked(move |_| (p.on_open)(url.clone()));
            let bin = SquircleBin::new(ROW_RADIUS);
            bin.set_child(Some(&button));
            let motion = gtk::EventControllerMotion::new();
            let (enter, leave) = (bin.downgrade(), bin.downgrade());
            motion.connect_enter(move |_, _, _| {
                if let Some(b) = enter.upgrade() {
                    b.set_background(Some(hover_bg()));
                }
            });
            motion.connect_leave(move |_| {
                if let Some(b) = leave.upgrade() {
                    b.set_background(None);
                }
            });
            bin.add_controller(motion);
            self.list.append(&bin);
            self.rows.borrow_mut().push((bin.clone(), e.url.clone()));
        }
    }
}
