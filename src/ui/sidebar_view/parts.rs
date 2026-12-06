//! Small building blocks of the sidebar: buttons, hover backgrounds, favicons.

use super::*;

pub(super) fn icon_button(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .css_classes(["flat", "icon-button"])
        .valign(gtk::Align::Center)
        .build()
}

/// Wraps an icon button in a round hover background (radius = half the 32 px button).
pub(super) fn round_hover(button: &gtk::Button) -> SquircleBin {
    let bin = hover_bin(ICON_HOVER_RADIUS, None);
    bin.set_child(Some(button));
    bin.set_valign(gtk::Align::Center);
    bin.set_halign(gtk::Align::Center);
    bin
}

pub(super) fn emit(on: &OnAction, button: &gtk::Button, make: impl Fn() -> SidebarAction + 'static) {
    let on = on.clone();
    button.connect_clicked(move |_| on(make()));
}

/// A squircle container whose background lights up on hover (unless `base` is set).
pub(super) fn hover_bin(radius: f64, base: Option<gdk::RGBA>) -> SquircleBin {
    let bin = SquircleBin::new(radius);
    bin.set_background(base);
    if base.is_none() {
        let motion = gtk::EventControllerMotion::new();
        let enter = bin.downgrade();
        motion.connect_enter(move |_, _, _| {
            if let Some(b) = enter.upgrade() {
                b.set_background(Some(hover_bg()));
            }
        });
        let leave = bin.downgrade();
        motion.connect_leave(move |_| {
            if let Some(b) = leave.upgrade() {
                b.set_background(None);
            }
        });
        bin.add_controller(motion);
    }
    bin
}

pub(super) fn host_of(tab: &Tab) -> String {
    url::Url::parse(&tab.url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default()
}

/// Site icon: the page's favicon when known, otherwise a coloured letter tile.
pub(super) fn favicon(tab: &Tab, size: i32, letter_class: &str, icon: Option<&gdk::Texture>) -> SquircleBin {
    if let Some(texture) = icon {
        let tile = SquircleBin::new(if size > 16 { 5.0 } else { FAVICON_RADIUS });
        tile.set_size_request(size, size);
        tile.set_valign(gtk::Align::Center);
        tile.set_halign(gtk::Align::Center);
        let image = gtk::Image::from_paintable(Some(texture));
        image.set_pixel_size(size);
        tile.set_child(Some(&image));
        return tile;
    }
    let host = host_of(tab);
    let letter = host
        .trim_start_matches("www.")
        .chars()
        .next()
        .map_or_else(|| "·".into(), |c| c.to_uppercase().to_string());
    let tile = SquircleBin::new(if size > 16 { 6.0 } else { FAVICON_RADIUS });
    tile.set_background(Some(tile_color(&host)));
    tile.set_size_request(size, size);
    tile.set_valign(gtk::Align::Center);
    tile.set_halign(gtk::Align::Center);
    let label = gtk::Label::builder().label(letter).css_classes([letter_class]).build();
    tile.set_child(Some(&label));
    tile
}

pub(super) fn divider() -> gtk::Widget {
    gtk::Box::builder()
        .css_classes(["divider"])
        .height_request(1)
        .build()
        .upcast()
}
