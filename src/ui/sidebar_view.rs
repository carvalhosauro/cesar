//! Draws the `Sidebar` model as GTK widgets. Stateless: `render` rebuilds the body
//! from the model; user input is reported through `SidebarAction`.

use std::rc::Rc;

use adw::prelude::*;
use gtk::{gdk, pango};

use super::metrics::*;
use super::palette::AnimBin;
use super::panel_icon::PanelIcon;
use super::squircle_bin::SquircleBin;
use super::width_clip::WidthClip;
use crate::model::{Folder, FolderId, Place, Sidebar, Tab, TabId};

/// What a right-click was on.
#[derive(Clone, Copy)]
pub enum MenuTarget {
    Tab(TabId),
    Pin(TabId),
    Folder(FolderId),
}

pub enum SidebarAction {
    /// Right-click; coordinates are relative to the sidebar widget.
    ContextMenu(MenuTarget, f64, f64),
    /// A tab dragged and dropped onto `Place`.
    Move(TabId, Place),
    Activate(TabId),
    Close(TabId),
    Pin(TabId),
    Unpin(TabId),
    ToggleFolder(FolderId),
    /// Folded sidebar: show the folder's tabs in a popover.
    ShowFolder(FolderId),
    NewTab,
    ClearLoose,
    OpenAddress,
    Back,
    Forward,
    ToggleFold,
    /// Footer button: open the profile switcher.
    ProfileMenu,
}

/// Navigation info for the active tab, shown in the top bar and address row.
pub struct NavState {
    pub host: String,
    pub can_back: bool,
    pub can_forward: bool,
}

type OnAction = Rc<dyn Fn(SidebarAction)>;

type FolderWidgets = (gtk::Widget, Option<(gtk::Revealer, gtk::Image)>);

/// Known favicons by tab.
pub type Icons = std::collections::HashMap<TabId, gdk::Texture>;

pub struct SidebarView {
    clip: WidthClip,
    fold_icon: PanelIcon,
    /// Folder rows of the last render: row widget and, when expanded, its revealer + chevron.
    folders: std::cell::RefCell<std::collections::HashMap<FolderId, FolderWidgets>>,
    /// Widgets the palette grows from (rebuilt with the layout).
    address_widget: std::cell::RefCell<Option<gtk::Widget>>,
    new_tab_widget: std::cell::RefCell<Option<gtk::Widget>>,
    /// Icon of the folded layout's expand button (rebuilt with the layout).
    unfold_icon: std::cell::RefCell<Option<PanelIcon>>,
    root: gtk::Box,
    body: gtk::Box,
    nav_buttons: gtk::Box,
    top_spacer: gtk::Box,
    back: gtk::Button,
    forward: gtk::Button,
    on_action: OnAction,
    /// Profile colour for active pin ring, drop indicator and the profile dot.
    accent: std::cell::Cell<gdk::RGBA>,
    /// Footer profile button: dot, name and ↑ (folded: only the dot).
    profile_button: gtk::Button,
    profile_dot: SquircleBin,
    profile_name: gtk::Label,
    profile_arrow: gtk::Image,
    /// "Janela anônima · Nada é salvo no disco" (incognito, expanded only).
    incognito_notice: gtk::Label,
    /// Agent window: the tab the agent is working on (pulsing purple dot, purple ring).
    working: std::cell::Cell<Option<TabId>>,
    /// Tabs opened in the background and when: their rows animate in (see `ARRIVE_*`).
    /// Kept for the whole animation so a re-render mid-way resumes instead of cutting it.
    arriving: std::cell::RefCell<std::collections::HashMap<TabId, std::time::Instant>>,
    /// While the fold animation runs, `render` must not reset the width.
    animating: std::cell::Cell<bool>,
}

fn icon_button(icon: &str, tooltip: &str) -> gtk::Button {
    gtk::Button::builder()
        .icon_name(icon)
        .tooltip_text(tooltip)
        .css_classes(["flat", "icon-button"])
        .valign(gtk::Align::Center)
        .build()
}

/// Wraps an icon button in a round hover background (radius = half the 32 px button).
fn round_hover(button: &gtk::Button) -> SquircleBin {
    let bin = hover_bin(ICON_HOVER_RADIUS, None);
    bin.set_child(Some(button));
    bin.set_valign(gtk::Align::Center);
    bin.set_halign(gtk::Align::Center);
    bin
}

fn emit(on: &OnAction, button: &gtk::Button, make: impl Fn() -> SidebarAction + 'static) {
    let on = on.clone();
    button.connect_clicked(move |_| on(make()));
}

/// A squircle container whose background lights up on hover (unless `base` is set).
fn hover_bin(radius: f64, base: Option<gdk::RGBA>) -> SquircleBin {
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

fn host_of(tab: &Tab) -> String {
    url::Url::parse(&tab.url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default()
}

/// Site icon: the page's favicon when known, otherwise a coloured letter tile.
fn favicon(tab: &Tab, size: i32, letter_class: &str, icon: Option<&gdk::Texture>) -> SquircleBin {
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

impl SidebarView {
    #[expect(
        clippy::too_many_lines,
        reason = "pre-guardrail baseline; split when this function is next changed"
    )]
    pub fn new(on_action: impl Fn(SidebarAction) + 'static) -> Self {
        let on_action: OnAction = Rc::new(on_action);
        let root = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .css_classes(["cesar-sidebar"])
            .width_request(SIDEBAR_WIDTH)
            .hexpand(false)
            .build();

        let top = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(6)
            .height_request(32)
            .build();
        let controls = gtk::WindowControls::new(gtk::PackType::Start);
        controls.set_decoration_layout(Some("close,minimize,maximize:"));
        controls.set_valign(gtk::Align::Center);
        top.append(&controls);
        let spacer = gtk::Box::builder().hexpand(true).build();
        top.append(&spacer);
        let nav_buttons = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(2)
            .build();
        let fold = icon_button("cesar-sidebar", "Dobrar coluna · Ctrl+S");
        let fold_icon = PanelIcon::for_button(&fold, true);
        emit(&on_action, &fold, || SidebarAction::ToggleFold);
        let back = icon_button("go-previous-symbolic", "Voltar · Alt+←");
        emit(&on_action, &back, || SidebarAction::Back);
        let forward = icon_button("go-next-symbolic", "Avançar · Alt+→");
        emit(&on_action, &forward, || SidebarAction::Forward);
        nav_buttons.append(&round_hover(&fold));
        nav_buttons.append(&round_hover(&back));
        nav_buttons.append(&round_hover(&forward));
        top.append(&nav_buttons);
        let handle = gtk::WindowHandle::builder().child(&top).build();
        root.append(&handle);
        let incognito_notice = gtk::Label::builder()
            .label("<b>Janela anônima</b>\nNada é salvo no disco")
            .use_markup(true)
            .xalign(0.0)
            .visible(false)
            .css_classes(["incognito-notice"])
            .tooltip_text("Logins, histórico e abas somem ao fechar esta janela")
            .build();
        root.append(&incognito_notice);

        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .vexpand(true)
            .build();
        root.append(&body);

        let profile_dot = SquircleBin::new(5.0);
        profile_dot.set_size_request(10, 10);
        profile_dot.set_valign(gtk::Align::Center);
        profile_dot.set_background(Some(accent()));
        let profile_name = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(pango::EllipsizeMode::End)
            .max_width_chars(1)
            .css_classes(["profile-name"])
            .build();
        let profile_arrow = gtk::Image::from_icon_name("pan-up-symbolic");
        profile_arrow.add_css_class("chevron");
        let footer_row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .margin_start(10)
            .margin_end(10)
            .build();
        footer_row.append(&profile_dot);
        footer_row.append(&profile_name);
        footer_row.append(&profile_arrow);
        let profile_button = gtk::Button::builder()
            .child(&footer_row)
            .css_classes(["flat"])
            .height_request(34)
            .tooltip_text("Perfis")
            .build();
        emit(&on_action, &profile_button, || SidebarAction::ProfileMenu);
        let footer = hover_bin(ROW_RADIUS, None);
        footer.set_child(Some(&profile_button));
        root.append(&footer);

        let clip = WidthClip::new(&root);
        clip.set_width_request(SIDEBAR_WIDTH);
        SidebarView {
            clip,
            fold_icon,
            unfold_icon: std::cell::RefCell::new(None),
            address_widget: std::cell::RefCell::new(None),
            new_tab_widget: std::cell::RefCell::new(None),
            folders: std::cell::RefCell::new(std::collections::HashMap::new()),
            root,
            body,
            nav_buttons,
            top_spacer: spacer,
            back,
            forward,
            on_action,
            animating: std::cell::Cell::new(false),
            accent: std::cell::Cell::new(accent()),
            profile_button,
            profile_dot,
            profile_name,
            profile_arrow,
            incognito_notice,
            arriving: std::cell::RefCell::new(std::collections::HashMap::new()),
            working: std::cell::Cell::new(None),
        }
    }

    /// The widget to put in the window (the sidebar seen through its animated clip).
    pub fn widget(&self) -> &WidthClip {
        &self.clip
    }

    /// Fades the sidebar content in (after the folded/expanded layout is swapped).
    pub fn fade_in(&self) {
        let root = self.root.downgrade();
        let target = adw::CallbackAnimationTarget::new(move |v| {
            if let Some(r) = root.upgrade() {
                r.set_opacity(v);
            }
        });
        let anim = adw::TimedAnimation::new(&self.root, 0.0, 1.0, LAYOUT_FADE_MS, target);
        anim.set_easing(adw::Easing::EaseOutCubic);
        anim.play();
    }

    /// Makes `widget` draggable, carrying the tab id.
    fn drag_source(widget: &impl IsA<gtk::Widget>, id: TabId) {
        let source = gtk::DragSource::builder().actions(gdk::DragAction::MOVE).build();
        source.connect_prepare(move |_, _, _| Some(gdk::ContentProvider::for_value(&id.0.to_value())));
        let w = widget.as_ref().downgrade();
        source.connect_drag_begin(move |src, _| {
            if let Some(w) = w.upgrade() {
                src.set_icon(Some(&gtk::WidgetPaintable::new(Some(&w))), 0, 0);
            }
        });
        widget.add_controller(source);
    }

    /// Accepts a dropped tab on `widget` and reports it as moving to `place`.
    fn drop_target(&self, widget: &impl IsA<gtk::Widget>, place: Place) {
        let target = gtk::DropTarget::new(u64::static_type(), gdk::DragAction::MOVE);
        let on = self.on_action.clone();
        target.connect_drop(move |_, value, _, _| match value.get::<u64>() {
            Ok(id) => {
                on(SidebarAction::Move(TabId(id), place));
                true
            }
            Err(_) => false,
        });
        // Drop indicator: accent squircle border (CSS can't draw on SquircleBin), else CSS.
        let saved: Rc<std::cell::Cell<Option<(gdk::RGBA, f32)>>> = Rc::new(std::cell::Cell::new(None));
        let accent_color = self.accent.get();
        let (w, keep) = (widget.as_ref().downgrade(), saved.clone());
        target.connect_enter(move |_, _, _| {
            if let Some(w) = w.upgrade() {
                match w.downcast_ref::<SquircleBin>() {
                    Some(b) => {
                        keep.set(b.border());
                        b.set_border(Some((accent_color, 1.5)));
                    }
                    None => w.add_css_class("drop-target"),
                }
            }
            gdk::DragAction::MOVE
        });
        let w = widget.as_ref().downgrade();
        target.connect_leave(move |_| {
            if let Some(w) = w.upgrade() {
                match w.downcast_ref::<SquircleBin>() {
                    Some(b) => b.set_border(saved.get()),
                    None => w.remove_css_class("drop-target"),
                }
            }
        });
        widget.add_controller(target);
    }

    /// Reports right-clicks on `widget` as `SidebarAction::ContextMenu`.
    fn on_right_click(&self, widget: &impl IsA<gtk::Widget>, target: MenuTarget) {
        let gesture = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
        let on = self.on_action.clone();
        let root = self.root.downgrade();
        let source = widget.as_ref().downgrade();
        gesture.connect_pressed(move |g, _, x, y| {
            g.set_state(gtk::EventSequenceState::Claimed);
            if let (Some(root), Some(source)) = (root.upgrade(), source.upgrade())
                && let Some(p) = source.compute_point(&root, &gtk::graphene::Point::new(x as f32, y as f32))
            {
                on(SidebarAction::ContextMenu(target, f64::from(p.x()), f64::from(p.y())));
            }
        });
        widget.add_controller(gesture);
    }

    /// Animates the sidebar width between expanded and folded; `on_done` runs at the end.
    pub fn animate_width(&self, from: i32, to: i32, on_done: impl Fn() + 'static) {
        self.animating.set(true);
        let clip = self.clip.downgrade();
        let target = adw::CallbackAnimationTarget::new(move |v| {
            if let Some(c) = clip.upgrade() {
                c.set_width_request(v.round() as i32);
            }
        });
        let anim = adw::TimedAnimation::new(&self.clip, f64::from(from), f64::from(to), FOLD_ANIMATION_MS, target);
        anim.set_easing(adw::Easing::EaseOutCubic);
        anim.connect_done(move |_| on_done());
        anim.play();
    }

    /// Animates both fold icons (expanded and folded layouts) towards `expanded`.
    pub fn animate_fold_icons(&self, expanded: bool) {
        self.fold_icon.animate_expanded(expanded);
        if let Some(icon) = self.unfold_icon.borrow().as_ref() {
            icon.animate_expanded(expanded);
        }
    }

    pub fn set_accent(&self, color: gdk::RGBA) {
        self.accent.set(color);
        self.profile_dot.set_background(Some(color));
    }

    /// Marks the tab the agent is acting on (None clears it); takes effect on render.
    pub fn set_working(&self, id: Option<TabId>) {
        self.working.set(id);
    }

    pub fn working(&self) -> Option<TabId> {
        self.working.get()
    }

    /// The next renders animate `id`'s row in (slide down, list grows, glow fades).
    pub fn mark_arriving(&self, id: TabId) {
        self.arriving.borrow_mut().insert(id, std::time::Instant::now());
    }

    pub fn set_profile_name(&self, name: &str) {
        self.profile_name.set_label(name);
        self.profile_button.set_tooltip_text(Some(&format!("Perfil: {name}")));
    }

    /// Agent window: no profile switcher (its profile is fixed).
    pub fn hide_profile_switcher(&self) {
        if let Some(footer) = self.profile_button.parent() {
            footer.set_visible(false);
        }
    }

    /// Incognito window: purple sidebar, a notice at the top, no profile switcher.
    pub fn set_incognito(&self) {
        self.root.add_css_class("incognito");
        if let Some(footer) = self.profile_button.parent() {
            footer.set_visible(false);
        }
        self.incognito_notice.set_visible(!self.root.has_css_class("folded"));
    }

    /// The footer button the profile menu (and form) grow from.
    pub fn profile_anchor(&self) -> gtk::Widget {
        self.profile_button.clone().upcast()
    }

    pub fn accent(&self) -> gdk::RGBA {
        self.accent.get()
    }

    pub fn set_animating(&self, on: bool) {
        self.animating.set(on);
    }

    pub fn render(&self, s: &Sidebar, folded: bool, nav: &NavState, icons: &Icons) {
        let width = if folded { SIDEBAR_WIDTH_FOLDED } else { SIDEBAR_WIDTH };
        self.root.set_width_request(width);
        if !self.animating.get() {
            self.clip.set_width_request(width);
            self.fold_icon.set_expanded(!folded);
        }
        if folded {
            self.root.add_css_class("folded");
        } else {
            self.root.remove_css_class("folded");
        }
        self.nav_buttons.set_visible(!folded);
        self.profile_name.set_visible(!folded);
        self.profile_arrow.set_visible(!folded);
        self.incognito_notice
            .set_visible(!folded && self.root.has_css_class("incognito"));
        // Folded, only the window controls stay in the top row; the spacer would add
        // box spacing and push the row past the 64 px sidebar.
        self.top_spacer.set_visible(!folded);
        self.back.set_sensitive(nav.can_back);
        self.forward.set_sensitive(nav.can_forward);
        self.folders.borrow_mut().clear();
        while let Some(child) = self.body.first_child() {
            self.body.remove(&child);
        }
        let active = s.active();

        let address = self.address_row(folded, nav);
        self.address_widget.replace(Some(address.clone()));
        self.body.append(&address);
        let incognito = self.root.has_css_class("incognito");
        if !incognito && !(folded && s.pins().is_empty()) {
            self.body.append(&self.pins(s, active, folded, icons));
            self.body.append(&divider());
        }

        let list = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .build();
        for f in s.folders() {
            list.append(&self.folder(s, f, active, folded, icons));
        }
        if !s.folders().is_empty() {
            let d = divider();
            d.set_margin_top(6);
            d.set_margin_bottom(6);
            list.append(&d);
        }
        let new_tab = if folded {
            self.folded_new_tab()
        } else {
            self.new_tab_row(!s.loose().is_empty())
        };
        self.new_tab_widget.replace(Some(new_tab.clone()));
        list.append(&new_tab);
        for (i, &id) in s.loose().iter().enumerate() {
            if let Some(tab) = s.tab(id) {
                list.append(&self.tab_row(tab, active == Some(id), folded, icons, Place::Loose(i)));
            }
        }
        let scroller = gtk::ScrolledWindow::builder()
            .child(&list)
            .vexpand(true)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .build();
        self.body.append(&scroller);
    }

    fn address_row(&self, folded: bool, nav: &NavState) -> gtk::Widget {
        if folded {
            let unfold = icon_button("cesar-sidebar", "Expandir coluna · Ctrl+S");
            self.unfold_icon.replace(Some(PanelIcon::for_button(&unfold, false)));
            emit(&self.on_action, &unfold, || SidebarAction::ToggleFold);
            let search = icon_button("cesar-search", "Buscar · Ctrl+T");
            emit(&self.on_action, &search, || SidebarAction::OpenAddress);
            let col = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(6)
                .halign(gtk::Align::Center)
                .build();
            col.append(&round_hover(&unfold));
            col.append(&round_hover(&search));
            return col.upcast();
        }
        let bin = SquircleBin::new(10.0);
        bin.set_background(Some(hover_bg()));
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .margin_start(12)
            .margin_end(12)
            .build();
        let shield = gtk::Image::from_icon_name("cesar-shield");
        shield.add_css_class("shield");
        row.append(&shield);
        let host = if nav.host.is_empty() {
            "Buscar ou digitar endereço".to_string()
        } else {
            nav.host.clone()
        };
        let label = gtk::Label::builder()
            .label(host)
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(pango::EllipsizeMode::End)
            .max_width_chars(1)
            .css_classes(["address-text"])
            .build();
        row.append(&label);
        let button = gtk::Button::builder()
            .child(&row)
            .css_classes(["flat"])
            .height_request(38)
            .tooltip_text("Buscar ou digitar endereço · Ctrl+L")
            .build();
        emit(&self.on_action, &button, || SidebarAction::OpenAddress);
        bin.set_child(Some(&button));
        bin.upcast()
    }

    fn pins(&self, s: &Sidebar, active: Option<TabId>, folded: bool, icons: &Icons) -> gtk::Widget {
        if s.pins().is_empty() {
            let bin = SquircleBin::new(PIN_RADIUS);
            bin.set_border(Some((subtle_border(), 1.0)));
            bin.set_height_request(40);
            bin.set_child(Some(
                &gtk::Label::builder()
                    .label("Fixe abas aqui · Ctrl+D")
                    .css_classes(["pins-empty"])
                    .build(),
            ));
            self.drop_target(&bin, Place::Pin(0));
            return bin.upcast();
        }
        let grid = gtk::Grid::builder()
            .column_spacing(6)
            .row_spacing(6)
            .column_homogeneous(true)
            .build();
        let cols = if folded { 1 } else { PIN_COLUMNS };
        for (i, &id) in s.pins().iter().enumerate() {
            let Some(tab) = s.tab(id) else { continue };
            let is_active = active == Some(id);
            let bin = SquircleBin::new(PIN_RADIUS);
            bin.set_background(Some(if is_active { selected_bg() } else { pin_bg() }));
            if is_active {
                bin.set_border(Some((self.accent.get(), 1.0)));
            }
            let button = gtk::Button::builder()
                .child(&favicon(tab, 20, "pin-letter", icons.get(&id)))
                .css_classes(["flat"])
                .height_request(40)
                .hexpand(true)
                .tooltip_text(tab.display_title())
                .build();
            emit(&self.on_action, &button, move || SidebarAction::Activate(id));
            bin.set_child(Some(&button));
            let overlay = gtk::Overlay::builder().child(&bin).css_classes(["pin"]).build();
            let unpin = gtk::Button::builder()
                .icon_name("cesar-unpin")
                .tooltip_text("Desafixar · Ctrl+D")
                .css_classes(["flat", "row-action"])
                .halign(gtk::Align::End)
                .valign(gtk::Align::Start)
                .build();
            emit(&self.on_action, &unpin, move || SidebarAction::Unpin(id));
            overlay.add_overlay(&unpin);
            self.on_right_click(&overlay, MenuTarget::Pin(id));
            Self::drag_source(&overlay, id);
            self.drop_target(&overlay, Place::Pin(i));
            grid.attach(&overlay, i as i32 % cols, i as i32 / cols, 1, 1);
        }
        // Keep the grid at `cols` columns even when the last row is not full.
        let n = s.pins().len() as i32;
        for i in n..((n + cols - 1) / cols) * cols {
            grid.attach(
                &gtk::Box::new(gtk::Orientation::Horizontal, 0),
                i % cols,
                i / cols,
                1,
                1,
            );
        }
        grid.upcast()
    }

    #[expect(
        clippy::too_many_lines,
        reason = "pre-guardrail baseline; split when this function is next changed"
    )]
    fn folder(&self, s: &Sidebar, f: &Folder, active: Option<TabId>, folded: bool, icons: &Icons) -> gtk::Widget {
        let col = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        let header = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        let chevron = gtk::Image::from_icon_name("pan-end-symbolic");
        chevron.add_css_class("chevron");
        if f.open {
            chevron.add_css_class("open");
        }
        if !folded {
            header.append(&chevron);
        }
        let folder_icon = gtk::Image::from_icon_name("folder-symbolic");
        folder_icon.add_css_class("folder-icon");
        header.append(&folder_icon);
        if !folded {
            header.append(
                &gtk::Label::builder()
                    .label(&f.name)
                    .xalign(0.0)
                    .hexpand(true)
                    .ellipsize(pango::EllipsizeMode::End)
                    .max_width_chars(1)
                    .css_classes(["folder-name"])
                    .build(),
            );
            header.append(
                &gtk::Label::builder()
                    .label(f.tabs.len().to_string())
                    .css_classes(["count"])
                    .build(),
            );
        } else {
            header.set_halign(gtk::Align::Center);
        }
        let button = gtk::Button::builder()
            .child(&header)
            .css_classes(["flat"])
            .height_request(34)
            .tooltip_text(format!("{} · {} abas", f.name, f.tabs.len()))
            .build();
        let id = f.id;
        if folded {
            emit(&self.on_action, &button, move || SidebarAction::ShowFolder(id));
        } else {
            emit(&self.on_action, &button, move || SidebarAction::ToggleFolder(id));
        }
        let bin = hover_bin(ROW_RADIUS, None);
        bin.set_child(Some(&button));
        self.on_right_click(&bin, MenuTarget::Folder(id));
        self.drop_target(&bin, Place::Folder(id, f.tabs.len()));
        col.append(&bin);
        if !folded {
            let tabs = gtk::Box::builder()
                .orientation(gtk::Orientation::Vertical)
                .spacing(2)
                .margin_start(16)
                .margin_top(2)
                .build();
            for (j, &tid) in f.tabs.iter().enumerate() {
                if let Some(tab) = s.tab(tid) {
                    tabs.append(&self.tab_row(tab, active == Some(tid), folded, icons, Place::Folder(f.id, j)));
                }
            }
            if f.tabs.is_empty() {
                tabs.append(
                    &gtk::Label::builder()
                        .label("Pasta vazia")
                        .xalign(0.0)
                        .margin_start(10)
                        .height_request(30)
                        .css_classes(["muted-action"])
                        .build(),
                );
            }
            let revealer = gtk::Revealer::builder()
                .child(&tabs)
                .reveal_child(f.open)
                .transition_type(gtk::RevealerTransitionType::SlideDown)
                .transition_duration(FOLDER_OPEN_MS)
                .build();
            col.append(&revealer);
            self.folders
                .borrow_mut()
                .insert(id, (bin.clone().upcast(), Some((revealer, chevron))));
        } else {
            self.folders.borrow_mut().insert(id, (bin.clone().upcast(), None));
        }
        col.upcast()
    }

    /// Animates a folder open/closed in place (expanded sidebar). False if it is not shown.
    pub fn animate_folder(&self, id: FolderId, open: bool) -> bool {
        let folders = self.folders.borrow();
        let Some((_, Some((revealer, chevron)))) = folders.get(&id) else {
            return false;
        };
        revealer.set_transition_duration(if open { FOLDER_OPEN_MS } else { FOLDER_CLOSE_MS });
        revealer.set_reveal_child(open);
        if open {
            chevron.add_css_class("open");
        } else {
            chevron.remove_css_class("open");
        }
        true
    }

    /// Where the "edit address" search grows from.
    pub fn address_anchor(&self) -> Option<gtk::Widget> {
        self.address_widget.borrow().clone()
    }

    /// Where the "new tab" search grows from.
    pub fn new_tab_anchor(&self) -> Option<gtk::Widget> {
        self.new_tab_widget.borrow().clone()
    }

    /// The folder's row, to anchor popovers (rename, folded tab list) to it.
    pub fn folder_anchor(&self, id: FolderId) -> Option<gtk::Widget> {
        self.folders.borrow().get(&id).map(|(w, _)| w.clone())
    }

    /// Popover listing a folder's tabs, growing from the folder row (folded sidebar).
    pub fn show_folder_tabs(&self, id: FolderId, s: &Sidebar, icons: &Icons) {
        let (Some(anchor), Some(folder)) = (self.folder_anchor(id), s.folders().iter().find(|f| f.id == id)) else {
            return;
        };
        let list = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(2)
            .margin_top(6)
            .margin_bottom(6)
            .margin_start(6)
            .margin_end(6)
            .width_request(240)
            .build();
        list.append(
            &gtk::Label::builder()
                .label(&folder.name)
                .xalign(0.0)
                .margin_start(8)
                .margin_bottom(4)
                .css_classes(["folder-name"])
                .build(),
        );
        let popover = gtk::Popover::builder()
            .child(&list)
            .position(gtk::PositionType::Right)
            .has_arrow(false)
            .build();
        for &tid in &folder.tabs {
            let Some(tab) = s.tab(tid) else { continue };
            let row = gtk::Box::builder()
                .orientation(gtk::Orientation::Horizontal)
                .spacing(10)
                .margin_start(8)
                .build();
            row.append(&favicon(tab, 16, "favicon-letter", icons.get(&tid)));
            row.append(
                &gtk::Label::builder()
                    .label(tab.display_title())
                    .xalign(0.0)
                    .hexpand(true)
                    .ellipsize(pango::EllipsizeMode::End)
                    .max_width_chars(1)
                    .css_classes(["tab-title"])
                    .build(),
            );
            let button = gtk::Button::builder()
                .child(&row)
                .css_classes(["flat"])
                .height_request(34)
                .build();
            let on = self.on_action.clone();
            let pop = popover.downgrade();
            button.connect_clicked(move |_| {
                if let Some(p) = pop.upgrade() {
                    p.popdown();
                }
                on(SidebarAction::Activate(tid));
            });
            let bin = hover_bin(ROW_RADIUS, None);
            bin.set_child(Some(&button));
            list.append(&bin);
        }
        if folder.tabs.is_empty() {
            list.append(
                &gtk::Label::builder()
                    .label("Pasta vazia")
                    .xalign(0.0)
                    .margin_start(8)
                    .css_classes(["muted-action"])
                    .build(),
            );
        }
        popover.set_parent(&anchor);
        popover.connect_closed(|p| {
            let p = p.clone();
            gtk::glib::idle_add_local_once(move || p.unparent());
        });
        popover.popup();
    }

    /// Inline rename field in a popover growing from the folder row.
    pub fn show_rename(&self, id: FolderId, current: &str, on_done: impl Fn(String) + 'static) {
        let Some(anchor) = self.folder_anchor(id) else { return };
        let entry = gtk::Entry::builder().text(current).width_chars(22).build();
        let popover = gtk::Popover::builder()
            .child(&entry)
            .position(gtk::PositionType::Bottom)
            .has_arrow(false)
            .build();
        let pop = popover.downgrade();
        entry.connect_activate(move |e| {
            on_done(e.text().to_string());
            if let Some(p) = pop.upgrade() {
                p.popdown();
            }
        });
        popover.set_parent(&anchor);
        popover.connect_closed(|p| {
            let p = p.clone();
            gtk::glib::idle_add_local_once(move || p.unparent());
        });
        popover.popup();
        entry.grab_focus();
        entry.select_region(0, -1);
    }

    /// Folded "Nova aba": a plus inside a dashed squircle.
    fn folded_new_tab(&self) -> gtk::Widget {
        let button = gtk::Button::builder()
            .icon_name("list-add-symbolic")
            .css_classes(["flat", "icon-button"])
            .tooltip_text("Nova aba · Ctrl+T")
            .height_request(34)
            .hexpand(true)
            .build();
        emit(&self.on_action, &button, || SidebarAction::NewTab);
        let bin = hover_bin(ROW_RADIUS, None);
        bin.set_border(Some((subtle_border(), 1.0)));
        bin.set_border_dash(&NEW_TAB_DASH);
        bin.set_child(Some(&button));
        bin.upcast()
    }

    fn new_tab_row(&self, can_clear: bool) -> gtk::Widget {
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(4)
            .build();
        let inner = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .margin_start(10)
            .build();
        inner.append(&gtk::Image::from_icon_name("list-add-symbolic"));
        inner.append(
            &gtk::Label::builder()
                .label("Nova aba")
                .css_classes(["muted-action"])
                .build(),
        );
        let new_tab = gtk::Button::builder()
            .child(&inner)
            .css_classes(["flat"])
            .height_request(34)
            .hexpand(true)
            .tooltip_text("Ctrl+T")
            .build();
        emit(&self.on_action, &new_tab, || SidebarAction::NewTab);
        let bin = hover_bin(ROW_RADIUS, None);
        bin.set_child(Some(&new_tab));
        bin.set_hexpand(true);
        row.append(&bin);
        if can_clear {
            let clear = gtk::Button::builder()
                .label("Limpar")
                .css_classes(["flat", "clear-button"])
                .tooltip_text("Arquiva as abas não fixadas")
                .height_request(26)
                .build();
            emit(&self.on_action, &clear, || SidebarAction::ClearLoose);
            clear.set_valign(gtk::Align::Center);
            row.append(&clear);
        }
        row.upcast()
    }

    /// `place` is where this row sits: a tab dropped on it goes there.
    #[expect(
        clippy::too_many_lines,
        reason = "pre-guardrail baseline; split when this function is next changed"
    )]
    fn tab_row(&self, tab: &Tab, is_active: bool, folded: bool, icons: &Icons, place: Place) -> gtk::Widget {
        let id = tab.id;
        let row = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(2)
            .css_classes(["tab-row"])
            .build();
        if is_active {
            row.add_css_class("active");
        }
        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(10)
            .margin_start(if folded { 0 } else { 10 })
            .build();
        content.append(&favicon(tab, 16, "favicon-letter", icons.get(&tab.id)));
        if folded {
            content.set_halign(gtk::Align::Center);
        } else {
            let title = gtk::Label::builder()
                .label(tab.display_title())
                .xalign(0.0)
                .hexpand(true)
                .ellipsize(pango::EllipsizeMode::End)
                .max_width_chars(1)
                .css_classes(["tab-title"])
                .build();
            if is_active {
                title.add_css_class("active");
            }
            content.append(&title);
        }
        let working = self.working.get() == Some(id);
        if working {
            let dot = gtk::Box::builder()
                .css_classes(["agent-working"])
                .width_request(8)
                .height_request(8)
                .valign(gtk::Align::Center)
                .halign(gtk::Align::Center)
                .margin_end(if folded { 0 } else { 6 })
                .tooltip_text("Claude está usando esta aba")
                .build();
            content.append(&dot);
        }
        let open = gtk::Button::builder()
            .child(&content)
            .css_classes(["flat"])
            .height_request(34)
            .hexpand(true)
            .tooltip_text(if folded { tab.display_title() } else { host_of(tab) })
            .build();
        emit(&self.on_action, &open, move || SidebarAction::Activate(id));
        row.append(&open);
        if !folded {
            if !self.root.has_css_class("incognito") {
                let pin = gtk::Button::builder()
                    .icon_name("cesar-pin")
                    .tooltip_text("Fixar · Ctrl+D")
                    .css_classes(["flat", "row-action"])
                    .build();
                emit(&self.on_action, &pin, move || SidebarAction::Pin(id));
                row.append(&pin);
            }
            let close = gtk::Button::builder()
                .icon_name("window-close-symbolic")
                .tooltip_text("Fechar · Ctrl+W")
                .css_classes(["flat", "row-action", "close"])
                .margin_end(4)
                .build();
            emit(&self.on_action, &close, move || SidebarAction::Close(id));
            row.append(&close);
        }
        let bin = hover_bin(ROW_RADIUS, if is_active { Some(selected_bg()) } else { None });
        bin.set_child(Some(&row));
        if working {
            bin.set_border(gdk::RGBA::parse(super::agent_bar::AGENT_PURPLE).ok().map(|c| (c, 1.0)));
        }
        self.on_right_click(&bin, MenuTarget::Tab(id));
        // Middle click closes the tab, as in other browsers.
        let middle = gtk::GestureClick::builder().button(gdk::BUTTON_MIDDLE).build();
        let on = self.on_action.clone();
        middle.connect_released(move |g, _, x, y| {
            let inside = g
                .widget()
                .is_some_and(|w| x >= 0.0 && y >= 0.0 && x < f64::from(w.width()) && y < f64::from(w.height()));
            if inside {
                g.set_state(gtk::EventSequenceState::Claimed);
                on(SidebarAction::Close(id));
            }
        });
        bin.add_controller(middle);
        Self::drag_source(&bin, id);
        self.drop_target(&bin, place);
        self.arrive(id, bin, is_active)
    }

    /// Wraps a just-opened tab's row in its arrival animation; other rows pass through.
    fn arrive(&self, id: TabId, bin: SquircleBin, is_active: bool) -> gtk::Widget {
        let elapsed = {
            let mut arriving = self.arriving.borrow_mut();
            let Some(start) = arriving.get(&id).copied() else {
                return bin.upcast();
            };
            let ms = start.elapsed().as_millis() as u32;
            if ms >= ARRIVE_GLOW_MS {
                arriving.remove(&id);
                return bin.upcast();
            }
            ms
        };
        // Resumes where the previous render left off.
        let resume = |total: u32| {
            (
                (f64::from(elapsed) / f64::from(total)).min(1.0),
                total.saturating_sub(elapsed),
            )
        };
        let play = |widget: &gtk::Widget, from: f64, ms: u32, easing: adw::Easing, f: Box<dyn Fn(f64)>| {
            let a = adw::TimedAnimation::new(widget, from, 1.0, ms.max(1), adw::CallbackAnimationTarget::new(f));
            a.set_easing(easing);
            a.play();
        };

        // Glow: accent tint fading back to the row's normal background.
        if !is_active {
            let (p, left) = resume(ARRIVE_GLOW_MS);
            let accent = self.accent.get();
            let b = bin.downgrade();
            play(
                bin.upcast_ref(),
                p,
                left,
                adw::Easing::EaseInCubic,
                Box::new(move |t| {
                    if let Some(b) = b.upgrade() {
                        let alpha = 0.28 * (1.0 - t) as f32;
                        b.set_background(
                            (t < 1.0).then(|| gdk::RGBA::new(accent.red(), accent.green(), accent.blue(), alpha)),
                        );
                    }
                }),
            );
        }

        // Slide: the row drops into place while fading in.
        let anim = AnimBin::new(&bin);
        let (p, left) = resume(ARRIVE_SLIDE_MS);
        anim.set_from((0.0, -ARRIVE_DROP));
        anim.set_progress(p);
        if p < 1.0 {
            let a = anim.downgrade();
            play(
                anim.upcast_ref(),
                p,
                left,
                adw::Easing::EaseOutCubic,
                Box::new(move |t| {
                    if let Some(a) = a.upgrade() {
                        a.set_progress(t);
                    }
                }),
            );
        }

        // Grow: the list opens room for the row instead of jumping.
        let revealer = gtk::Revealer::builder()
            .child(&anim)
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .build();
        let (p, left) = resume(ARRIVE_GROW_MS);
        if p < 1.0 {
            revealer.set_transition_duration(left);
            revealer.connect_map(|r| r.set_reveal_child(true));
        } else {
            revealer.set_transition_duration(0);
            revealer.set_reveal_child(true);
        }
        revealer.upcast()
    }
}

fn divider() -> gtk::Widget {
    gtk::Box::builder()
        .css_classes(["divider"])
        .height_request(1)
        .build()
        .upcast()
}
