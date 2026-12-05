//! Sizes and colours shared by the UI (values from the v1 design, §6.1–6.3 and §6.12).

use gtk::gdk;

pub const SIDEBAR_WIDTH: i32 = 252;
pub const SIDEBAR_WIDTH_FOLDED: i32 = 72;
pub const PIN_COLUMNS: i32 = 4;
pub const CONTENT_MARGIN: i32 = 8;
pub const WINDOW_RADIUS: f64 = 14.0;
/// `concentric(WINDOW_RADIUS, CONTENT_MARGIN)`.
pub const CONTENT_RADIUS: f64 = 6.0;
pub const POPOVER_RADIUS: f64 = 14.0;
pub const DIALOG_RADIUS: f64 = 16.0;
pub const PIN_RADIUS: f64 = 10.0;
pub const ROW_RADIUS: f64 = 8.0;
pub const FAVICON_RADIUS: f64 = 4.0;
pub const NEW_TAB_DASH: [f32; 2] = [3.0, 3.0];
/// Half of the 32 px icon button: a round hover background.
pub const ICON_HOVER_RADIUS: f64 = 16.0;
pub const FOLD_ANIMATION_MS: u32 = 320;
pub const LAYOUT_FADE_MS: u32 = 140;
pub const TOAST_SECONDS: u32 = 4;
/// Changes are written together at most this long after the first one (and on close or
/// profile switch). Loading 20 tabs used to cost 76 commits with a 500 ms debounce.
pub const SAVE_DELAY_MS: u64 = 4000;

pub fn hover_bg() -> gdk::RGBA {
    gdk::RGBA::new(1.0, 1.0, 1.0, 0.06)
}

pub fn selected_bg() -> gdk::RGBA {
    gdk::RGBA::new(1.0, 1.0, 1.0, 0.10)
}

pub fn pin_bg() -> gdk::RGBA {
    gdk::RGBA::new(1.0, 1.0, 1.0, 0.05)
}

pub fn subtle_border() -> gdk::RGBA {
    gdk::RGBA::new(1.0, 1.0, 1.0, 0.16)
}

pub fn accent() -> gdk::RGBA {
    gdk::RGBA::new(0.039, 0.518, 1.0, 1.0) // #0A84FF
}

/// Favicon tile colour picked from the host so the same site keeps the same colour.
pub fn tile_color(host: &str) -> gdk::RGBA {
    const PALETTE: [(f32, f32, f32); 6] = [
        (0.85, 0.19, 0.15),
        (0.80, 0.0, 0.0),
        (0.34, 0.38, 0.42),
        (0.23, 0.43, 0.65),
        (0.36, 0.29, 0.54),
        (0.39, 0.39, 0.40),
    ];
    let h = host
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(u32::from(b)));
    let (r, g, b) = PALETTE[(h as usize) % PALETTE.len()];
    gdk::RGBA::new(r, g, b, 1.0)
}

/// How often idle tabs are checked for sleeping.
pub const SLEEP_CHECK_SECONDS: u32 = 30;

/// Folder expand (open) and collapse (close, faster) durations.
pub const FOLDER_OPEN_MS: u32 = 220;
pub const FOLDER_CLOSE_MS: u32 = 150;

/// A tab opened in the background: its row slides down into place (and the list grows)
/// while a soft accent glow fades out, so the eye catches where it landed.
pub const ARRIVE_SLIDE_MS: u32 = 360;
pub const ARRIVE_GROW_MS: u32 = 220;
pub const ARRIVE_GLOW_MS: u32 = 1400;
/// Distance the arriving row travels down, in px.
pub const ARRIVE_DROP: f64 = 36.0;
