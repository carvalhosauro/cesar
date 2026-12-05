//! Temporary address dialog for Ctrl+T / Ctrl+L. Replaced by the Spotlight-style search in plan 2.

use adw::prelude::*;

pub fn ask_address(parent: &impl IsA<gtk::Widget>, initial: &str, on_submit: impl Fn(String) + 'static) {
    let entry = gtk::Entry::builder()
        .text(initial)
        .placeholder_text("Buscar ou digitar endereço")
        .css_classes(["address-entry"])
        .hexpand(true)
        .build();
    let content = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .margin_top(18)
        .margin_bottom(18)
        .margin_start(18)
        .margin_end(18)
        .build();
    content.append(&entry);
    let dialog = adw::Dialog::builder()
        .title("Abrir endereço")
        .content_width(560)
        .child(&content)
        .build();
    let d = dialog.downgrade();
    entry.connect_activate(move |e| {
        on_submit(e.text().to_string());
        if let Some(d) = d.upgrade() {
            d.close();
        }
    });
    dialog.present(Some(parent));
    entry.grab_focus();
    entry.select_region(0, -1);
}
