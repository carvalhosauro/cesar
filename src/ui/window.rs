//! Main window: sidebar + page stack, shortcuts, toasts. Wires the model, the engine
//! and the sidebar view together.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use webkit6::prelude::*;

use super::agent_bar::{AGENT_PURPLE, AgentBar};
use super::history_panel::HistoryPanel;
use super::metrics::*;
use super::palette::{Palette, PaletteItem, PaletteMode, PalettePick};
use super::profile_form::{FormResult, ProfileForm};
use super::profile_menu::{ProfileMenu, ProfilePick};
use super::sidebar_view::{Icons, MenuTarget, NavState, SidebarAction, SidebarView};
use super::squircle_bin::SquircleBin;
use crate::agent::protocol::{Content, Reply};
use crate::agent::tools::{Call, NavTarget};
use crate::engine::Engine;
use crate::model::{FolderId, Sidebar, TabId};
use crate::profile::{profile_paths, remove_profile_dirs};
use crate::profiles::{AGENT_ID, BlockLevel, DEFAULT_ID, Profile, Profiles};
use crate::sleep::{AwakeTab, SleepPolicy, tabs_to_sleep};
use crate::store::Store;
use crate::url_input::site_key;
use crate::webkit_factory::WebKitFactory;

fn profiles_file() -> std::path::PathBuf {
    gtk::glib::user_data_dir().join("cesar").join("profiles.json")
}

/// Paths, session store and saved sidebar of a profile.
#[expect(clippy::expect_used, reason = "DEFAULT_ID is a constant valid id")]
fn open_profile(id: &str) -> (crate::profile::ProfilePaths, Option<Store>, Sidebar) {
    let paths = profile_paths(&gtk::glib::user_data_dir(), &gtk::glib::user_cache_dir(), id)
        .or_else(|_| profile_paths(&gtk::glib::user_data_dir(), &gtk::glib::user_cache_dir(), DEFAULT_ID))
        .expect("default profile id is valid");
    match Store::open_and_load(&paths.db) {
        Ok((st, sidebar)) => (paths, Some(st), sidebar),
        Err(e) => {
            gtk::glib::g_warning!("cesar", "cannot open session store: {e:?}");
            (paths, None, Sidebar::new())
        }
    }
}
const EMPTY_PAGE: &str = "empty";
/// How long agent navigation waits for a page to finish loading.
const AGENT_LOAD_TIMEOUT_S: u32 = 30;
/// Wait before deleting a removed profile's folders (its network session shuts down).
const PROFILE_DELETE_DELAY_S: u32 = 3;
const MIDDLE_BUTTON: u32 = 2;
const HISTORY_PANEL_LIMIT: usize = 500;
/// Icon name of the app (menu, panel launcher; hicolor `app.cesar.Cesar.png`).
pub const APP_ICON: &str = "app.cesar.Cesar";
/// Icon the window itself reports (Alt+Tab switcher); hicolor `app.cesar.Cesar.Window.png`.
pub const WINDOW_ICON: &str = "app.cesar.Cesar.Window";
/// Logo shown on the empty page, embedded so it never depends on install paths.
const LOGO_PNG: &[u8] = include_bytes!("../../resources/logo/cesar-logo-160.png");
const EMPTY_LOGO_SIZE: i32 = 120;

/// Shown when no tab is open: the logo and how to open a tab.
fn empty_page() -> gtk::Widget {
    let page = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(18)
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Center)
        .build();
    if let Ok(texture) = gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_static(LOGO_PNG)) {
        let logo = gtk::Picture::for_paintable(&texture);
        logo.set_size_request(EMPTY_LOGO_SIZE, EMPTY_LOGO_SIZE);
        logo.set_can_shrink(true);
        logo.add_css_class("empty-logo");
        page.append(&logo);
    }
    page.append(
        &gtk::Label::builder()
            .label("Ctrl+T para abrir uma aba")
            .css_classes(["empty-page"])
            .build(),
    );
    page.upcast()
}

struct Inner {
    kind: WindowKind,
    /// Agent window only: the "Claude está navegando" strip with Parar / questions.
    agent_bar: Option<AgentBar>,
    /// Agent calls received so far (the newest keeps the sidebar's working mark).
    agent_calls: Cell<u64>,
    /// Tabs the agent opened or acted on: the purple frame and strip show only while
    /// the user is looking at one of them.
    agent_tabs: RefCell<std::collections::HashSet<TabId>>,
    /// The agent's own "current tab" (the user may be looking at another one).
    agent_current: Cell<Option<TabId>>,
    /// Agent calls not answered yet (the script-submit guard applies only meanwhile).
    agent_in_flight: Cell<u32>,
    /// Until when the user's Permitir lets form navigations through.
    agent_form_ok_until: Cell<Option<std::time::Instant>>,
    /// A form submission by page script that the guard blocked (reported by `settle`).
    agent_blocked_submit: RefCell<Option<String>>,
    /// The page frame (agent window: purple border on agent tabs).
    frame: SquircleBin,
    /// Invisible, full-size layer for pages the agent uses off-screen.
    backstage: gtk::Overlay,
    /// Agent window only: recent requests per tab (`network` tool), each with a sequence
    /// number so the response can fill in its status later.
    net_log: RefCell<std::collections::HashMap<TabId, std::collections::VecDeque<(u64, serde_json::Value)>>>,
    /// Bumped on every profile switch (and on close): async results started before it
    /// (favicon lookups) are dropped instead of landing on the new profile's tabs.
    generation: Cell<u64>,
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    stack: gtk::Stack,
    load_bar: gtk::ProgressBar,
    sidebar_view: SidebarView,
    sidebar: RefCell<Sidebar>,
    engine: RefCell<Engine<WebKitFactory>>,
    folded: Cell<bool>,
    store: RefCell<Option<Store>>,
    save_source: RefCell<Option<gtk::glib::SourceId>>,
    /// The toast on screen; replaced (dismissed) when a newer undoable action happens.
    current_toast: RefCell<Option<adw::Toast>>,
    /// The zoom toast while it is on screen: further zoom steps update its text in place.
    zoom_toast: RefCell<Option<adw::Toast>>,
    /// A sidebar redraw is already queued for the next idle.
    render_pending: Cell<bool>,
    /// Favicons by tab, and tabs whose favicon was already asked from the database.
    icons: RefCell<Icons>,
    icons_requested: RefCell<std::collections::HashSet<TabId>>,
    /// Site each known favicon belongs to: kept while the tab stays on that site.
    icon_sites: RefCell<std::collections::HashMap<TabId, Option<String>>>,
    /// Ctrl+Tab in progress: the recent-order snapshot and the position reached.
    tab_cycle: RefCell<Option<(Vec<TabId>, usize)>>,
    /// Spotlight-style search and command palette.
    palette: Palette,
    /// All profiles and the one this window shows.
    profiles: RefCell<Profiles>,
    profile: RefCell<Profile>,
    /// Last compiled content-blocker filter (re-applied when the profile changes).
    filter: RefCell<Option<webkit6::UserContentFilter>>,
    /// CSS carrying the profile colour (load bar).
    accent_css: gtk::CssProvider,
    history_panel: HistoryPanel,
    /// Profile switcher above the sidebar footer.
    profile_menu: ProfileMenu,
    /// "Novo perfil" / "Editar perfil" dialog.
    profile_form: ProfileForm,
    /// The open right-click menu, parented to the sidebar.
    menu: RefCell<Option<gtk::PopoverMenu>>,
    /// When each loaded tab was last shown (for putting idle tabs to sleep).
    last_used: RefCell<std::collections::HashMap<TabId, std::time::Instant>>,
}

type Shared = Rc<Inner>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WindowKind {
    Normal,
    /// Ephemeral session, no store: nothing reaches the disk.
    Incognito,
    /// Driven by an agent over MCP: own profile `agente`, purple border, Parar strip.
    Agent,
}

/// CSS class of the agent window (`main.rs` skips it when re-presenting).
pub const AGENT_CLASS: &str = "agent";

/// CSS class carried by incognito windows (`main.rs` skips them when re-presenting).
pub const INCOGNITO_CLASS: &str = "incognito";

pub fn build_window(app: &adw::Application, kind: WindowKind) -> adw::ApplicationWindow {
    build(app, kind, None)
}

/// Settings an incognito window takes from the window that opened it, so it never reads
/// (or repairs) profiles.json nor downloads the ad-block lists again.
struct Seed {
    profile: Profile,
    filter: Option<webkit6::UserContentFilter>,
}

#[expect(
    clippy::too_many_lines,
    reason = "pre-guardrail baseline; split when this function is next changed"
)]
fn build(app: &adw::Application, kind: WindowKind, seed: Option<Seed>) -> adw::ApplicationWindow {
    let incognito = kind == WindowKind::Incognito;
    let agent = kind == WindowKind::Agent;
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    load_css();

    let profiles_path = profiles_file();
    let (profiles, seed_filter) = match seed {
        Some(seed) => (
            Profiles {
                last: seed.profile.id.clone(),
                list: vec![seed.profile],
            },
            seed.filter,
        ),
        None if agent => (
            Profiles {
                last: AGENT_ID.into(),
                list: vec![Profile {
                    id: AGENT_ID.into(),
                    name: "Agente".into(),
                    color: AGENT_PURPLE.into(),
                    engine: crate::url_input::SearchEngine::DuckDuckGo,
                    block: BlockLevel::Standard,
                }],
            },
            None,
        ),
        None => (Profiles::load(&profiles_path), None),
    };
    let profile = profiles.get(&profiles.last).unwrap_or(&profiles.list[0]).clone();
    let (factory, store, restored) = if incognito {
        (WebKitFactory::ephemeral(), None, Sidebar::new())
    } else {
        if !agent {
            let _ = profiles.save(&profiles_path);
        }
        let (paths, store, restored) = open_profile(&profile.id);
        (WebKitFactory::new(&paths), store, restored)
    };
    factory.set_blocking(profile.block != BlockLevel::Off);
    if agent {
        factory.add_user_script(webkit6::UserScript::new(
            AGENT_CONSOLE_JS,
            webkit6::UserContentInjectedFrames::TopFrame,
            webkit6::UserScriptInjectionTime::Start,
            &[],
            &[],
        ));
    }

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(match kind {
            WindowKind::Incognito => "Cesar — anônima",
            WindowKind::Agent => "Cesar — agente",
            WindowKind::Normal => "Cesar",
        })
        .icon_name(WINDOW_ICON)
        .default_width(1280)
        .default_height(800)
        .build();
    // Add, don't replace: the default window classes carry libadwaita's rounded
    // corners and content clipping.
    window.add_css_class("cesar");
    if incognito {
        window.add_css_class(INCOGNITO_CLASS);
    }
    if agent {
        window.add_css_class(AGENT_CLASS);
    }
    let stack = gtk::Stack::builder().hexpand(true).vexpand(true).build();
    stack.add_named(&empty_page(), Some(EMPTY_PAGE));
    // Thin load bar over the top of the page, shown only while the active page loads.
    let load_bar = gtk::ProgressBar::builder()
        .css_classes(["load-bar"])
        .valign(gtk::Align::Start)
        .visible(false)
        .can_target(false)
        .build();
    let page_area = gtk::Overlay::builder().child(&stack).build();
    // Backstage: pages the agent works on while the user looks at another tab. They
    // need a real size to lay out and render (screenshots), but stay invisible and
    // never take input.
    let backstage = gtk::Overlay::builder()
        .child(&gtk::Box::builder().hexpand(true).vexpand(true).build())
        .opacity(0.0)
        .can_target(false)
        .can_focus(false)
        .build();
    page_area.add_overlay(&backstage);
    page_area.add_overlay(&load_bar);
    let agent_bar = agent.then(AgentBar::new);
    if let Some(bar) = &agent_bar {
        page_area.add_overlay(bar.widget());
    }
    let page_area_ref = page_area.clone();
    let frame = SquircleBin::new(CONTENT_RADIUS);
    frame.set_child(Some(&page_area));
    frame.set_background(Some(gtk::gdk::RGBA::new(0.086, 0.086, 0.094, 1.0)));

    frame.set_fallback_rounded(std::env::var("CESAR_ROUNDED_CLIP").is_ok_and(|v| v == "1"));
    frame.set_margin_top(CONTENT_MARGIN);
    frame.set_margin_bottom(CONTENT_MARGIN);
    frame.set_margin_end(CONTENT_MARGIN);
    frame.set_hexpand(true);

    let inner: Shared = Rc::new_cyclic(|weak: &std::rc::Weak<Inner>| {
        let provide = weak.clone();
        let pick = weak.clone();
        let palette = Palette::new(
            move |mode, query| {
                provide
                    .upgrade()
                    .map_or_else(Vec::new, |i| palette_items(&i, mode, query))
            },
            move |mode, choice| {
                if let Some(i) = pick.upgrade() {
                    on_palette_pick(&i, mode, choice);
                }
            },
        );
        let (hp, ho, hc) = (weak.clone(), weak.clone(), weak.clone());
        let history_panel = HistoryPanel::new(
            move |query| {
                hp.upgrade()
                    .and_then(|i| {
                        let store = i.store.borrow();
                        let st = store.as_ref()?;
                        if query.is_empty() {
                            st.recent_history(HISTORY_PANEL_LIMIT).ok()
                        } else {
                            st.search_history(query, HISTORY_PANEL_LIMIT).ok()
                        }
                    })
                    .unwrap_or_default()
            },
            move |url| {
                if let Some(i) = ho.upgrade() {
                    i.sidebar.borrow_mut().new_tab(&url);
                    i.history_panel.hide();
                    refresh(&i);
                }
            },
            move |since| {
                if let Some(i) = hc.upgrade() {
                    if let Some(store) = i.store.borrow_mut().as_mut() {
                        let _ = store.clear_history(since);
                    }
                    toast_plain(&i, "Histórico apagado");
                }
            },
        );
        let pm = weak.clone();
        let weak = weak.clone();
        let sidebar_view = SidebarView::new(move |action| {
            if let Some(inner) = weak.upgrade() {
                // Run after the click finishes: re-rendering destroys the clicked button.
                let weak = Rc::downgrade(&inner);
                gtk::glib::idle_add_local_once(move || {
                    if let Some(inner) = weak.upgrade() {
                        handle(&inner, action);
                    }
                });
            }
        });
        let pf = pm.clone();
        let profile_form = ProfileForm::new(move |result| {
            if let Some(i) = pf.upgrade() {
                form_done(&i, result);
            }
        });
        let profile_menu = ProfileMenu::new(&sidebar_view.profile_anchor(), move |pick| {
            if let Some(i) = pm.upgrade() {
                profile_pick(&i, pick);
            }
        });
        Inner {
            kind,
            agent_bar: agent_bar.clone(),
            agent_calls: Cell::new(0),
            agent_tabs: RefCell::new(std::collections::HashSet::new()),
            agent_current: Cell::new(None),
            agent_in_flight: Cell::new(0),
            agent_form_ok_until: Cell::new(None),
            agent_blocked_submit: RefCell::new(None),
            frame: frame.clone(),
            backstage: backstage.clone(),
            net_log: RefCell::new(std::collections::HashMap::new()),
            generation: Cell::new(0),
            profile_menu,
            profile_form,
            window: window.clone(),
            toasts: adw::ToastOverlay::new(),
            stack: stack.clone(),
            load_bar: load_bar.clone(),
            sidebar_view,
            sidebar: RefCell::new(restored),
            engine: RefCell::new(Engine::new(factory)),
            profiles: RefCell::new(profiles),
            profile: RefCell::new(profile.clone()),
            filter: RefCell::new(None),
            accent_css: gtk::CssProvider::new(),
            folded: Cell::new(false),
            store: RefCell::new(store),
            save_source: RefCell::new(None),
            current_toast: RefCell::new(None),
            zoom_toast: RefCell::new(None),
            render_pending: Cell::new(false),
            icons: RefCell::new(Icons::new()),
            icons_requested: RefCell::new(std::collections::HashSet::new()),
            icon_sites: RefCell::new(std::collections::HashMap::new()),
            tab_cycle: RefCell::new(None),
            menu: RefCell::new(None),
            palette,
            history_panel,
            last_used: RefCell::new(std::collections::HashMap::new()),
        }
    });

    let layout = gtk::Box::builder().orientation(gtk::Orientation::Horizontal).build();
    layout.append(inner.sidebar_view.widget());
    layout.append(&frame);
    page_area_ref.add_overlay(inner.history_panel.widget());
    let root = gtk::Overlay::builder().child(&layout).build();
    root.add_overlay(inner.palette.widget());
    root.add_overlay(inner.profile_form.widget());
    inner.profile_form.set_backdrop(&layout);
    inner.toasts.set_child(Some(&root));
    window.set_content(Some(&inner.toasts));
    install_shortcuts(&inner);
    if incognito {
        inner.sidebar_view.set_incognito();
    } else if agent {
        inner.sidebar_view.hide_profile_switcher();
        guard_agent_downloads(&inner);
        watch_agent_questions(app, &inner);
        AGENT_WINDOW.with(|w| w.replace(Rc::downgrade(&inner)));
    } else if let Some(display) = gtk::gdk::Display::default() {
        // Display-wide provider: only the normal window paints the profile colour.
        gtk::style_context_add_provider_for_display(
            &display,
            &inner.accent_css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }
    apply_accent(&inner);
    install_menu_actions(&inner);
    match seed_filter {
        Some(filter) => apply_filter(&inner, filter),
        None if !incognito => {
            let weak = Rc::downgrade(&inner);
            let data_home = gtk::glib::user_data_dir().join("cesar");
            let cache_home = gtk::glib::user_cache_dir().join("cesar");
            crate::adblock::blocker::start(&data_home.join("filters"), &cache_home.join("filters"), move |filter| {
                if let Some(inner) = weak.upgrade() {
                    apply_filter(&inner, filter);
                }
            });
        }
        // Opened before the lists were ready: no blocking in this window.
        None => {}
    }
    let weak = Rc::downgrade(&inner);
    gtk::glib::timeout_add_seconds_local(SLEEP_CHECK_SECONDS, move || match weak.upgrade() {
        Some(inner) => {
            sleep_idle_tabs(&inner);
            gtk::glib::ControlFlow::Continue
        }
        None => gtk::glib::ControlFlow::Break,
    });
    // The window owns this closure, and the closure owns the only strong reference to
    // `inner`: the app state lives exactly as long as the window. Every other callback
    // holds a weak reference.
    // Closing releases it (`teardown`): other windows may keep the app running.
    let keep_alive = RefCell::new(Some(inner.clone()));
    window.connect_close_request(move |_| {
        if let Some(inner) = keep_alive.take() {
            save_now(&inner);
            teardown(&inner);
        }
        gtk::glib::Propagation::Proceed
    });
    refresh(&inner);
    window
}

/// Frees what a closed window holds: its pages (an incognito window's logins and media
/// end here), store, profile popover and colour CSS.
fn teardown(inner: &Shared) {
    if let Some(bar) = &inner.agent_bar {
        bar.stop(); // ends any call still waiting on this window
    }
    inner.generation.set(inner.generation.get() + 1);
    let open: Vec<TabId> = inner.engine.borrow().ids();
    for tab in open {
        drop_view(inner, tab);
    }
    inner.store.replace(None);
    inner.profile_menu.destroy();
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_remove_provider_for_display(&display, &inner.accent_css);
    }
}

fn load_css() {
    // Display-wide: install once, not once per window.
    thread_local!(static LOADED: Cell<bool> = const { Cell::new(false) });
    if LOADED.with(|l| l.replace(true)) {
        return;
    }
    let provider = gtk::CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        // Dev: icons from the source tree. Packaging (Flatpak) installs them under hicolor.
        gtk::IconTheme::for_display(&display).add_search_path(concat!(env!("CARGO_MANIFEST_DIR"), "/resources/icons"));
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "pre-guardrail baseline; split when this function is next changed"
)]
fn install_shortcuts(inner: &Shared) {
    let controller = gtk::ShortcutController::new();
    controller.set_scope(gtk::ShortcutScope::Global);
    let bind = |accel: &str, action: fn() -> SidebarAction| {
        let weak = Rc::downgrade(inner);
        let shortcut = gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string(accel),
            Some(gtk::CallbackAction::new(move |_, _| {
                if let Some(inner) = weak.upgrade() {
                    handle(&inner, action());
                }
                gtk::glib::Propagation::Stop
            })),
        );
        controller.add_shortcut(shortcut);
    };
    bind("<Control>t", || SidebarAction::NewTab);
    bind("<Control>l", || SidebarAction::OpenAddress);
    bind("<Control>s", || SidebarAction::ToggleFold);
    let weak = Rc::downgrade(inner);
    controller.add_shortcut(gtk::Shortcut::new(
        gtk::ShortcutTrigger::parse_string("<Control><Shift>n"),
        Some(gtk::CallbackAction::new(move |_, _| {
            if let Some(inner) = weak.upgrade() {
                open_incognito(&inner);
            }
            gtk::glib::Propagation::Stop
        })),
    ));
    // Actions that need the active tab are resolved in `handle_active`.
    for (accel, which) in [
        ("<Control>w", ActiveOp::Close),
        ("<Control>d", ActiveOp::TogglePin),
        ("<Control><Shift>t", ActiveOp::Undo),
    ] {
        let weak = Rc::downgrade(inner);
        controller.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string(accel),
            Some(gtk::CallbackAction::new(move |_, _| {
                if let Some(inner) = weak.upgrade() {
                    handle_active(&inner, which);
                }
                gtk::glib::Propagation::Stop
            })),
        ));
    }
    inner.window.add_controller(controller);

    // Ctrl+Tab is caught in the capture phase, before GTK's focus navigation or the page
    // can consume it. Releasing Ctrl ends the cycle; the tab reached stays active.
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = Rc::downgrade(inner);
    keys.connect_key_pressed(move |_, key, _, state| {
        use gtk::gdk::{Key, ModifierType};
        let Some(inner) = weak.upgrade() else {
            return gtk::glib::Propagation::Proceed;
        };
        if modal_open(&inner) {
            return gtk::glib::Propagation::Proceed;
        }
        let ctrl = state.contains(ModifierType::CONTROL_MASK);
        let alt = state.contains(ModifierType::ALT_MASK);
        let shift = state.contains(ModifierType::SHIFT_MASK);
        match key {
            Key::Tab if ctrl => cycle_recent(&inner, 1),
            Key::ISO_Left_Tab if ctrl => cycle_recent(&inner, -1),
            Key::Left if alt => handle(&inner, SidebarAction::Back),
            Key::Right if alt => handle(&inner, SidebarAction::Forward),
            Key::r | Key::R if ctrl && !shift => reload_active(&inner),
            Key::F5 => reload_active(&inner),
            Key::F12 => toggle_inspector(&inner),
            Key::equal | Key::plus | Key::KP_Add if ctrl => zoom_active(&inner, 1),
            Key::minus | Key::KP_Subtract if ctrl => zoom_active(&inner, -1),
            Key::_0 | Key::KP_0 if ctrl => zoom_active(&inner, 0),
            Key::i | Key::I if ctrl && shift => toggle_inspector(&inner),
            Key::c | Key::C if ctrl && shift => copy_active_url(&inner),
            _ => return gtk::glib::Propagation::Proceed,
        }
        gtk::glib::Propagation::Stop
    });
    inner.window.add_controller(keys);

    // Ctrl+K and Ctrl+Y run in the bubble phase: web apps that use them (Slack/GitHub
    // quick switcher, Docs redo) get them first; otherwise they reach Cesar.
    let late = gtk::EventControllerKey::new();
    late.set_propagation_phase(gtk::PropagationPhase::Bubble);
    let weak = Rc::downgrade(inner);
    late.connect_key_pressed(move |_, key, _, state| {
        use gtk::gdk::{Key, ModifierType};
        let Some(inner) = weak.upgrade() else {
            return gtk::glib::Propagation::Proceed;
        };
        if modal_open(&inner) {
            return gtk::glib::Propagation::Proceed;
        }
        if !state.contains(ModifierType::CONTROL_MASK) {
            return gtk::glib::Propagation::Proceed;
        }
        match key {
            Key::k | Key::K => {
                let from = inner.sidebar_view.address_anchor();
                inner.palette.open(PaletteMode::Commands, "", from.as_ref());
            }
            Key::y | Key::Y => toggle_history(&inner),
            _ => return gtk::glib::Propagation::Proceed,
        }
        gtk::glib::Propagation::Stop
    });
    inner.window.add_controller(late);

    // Ctrl+scroll zooms the page (caught before the page scrolls).
    let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    scroll.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = Rc::downgrade(inner);
    // Touchpads send many small deltas: one zoom step per full wheel notch (|Δ| ≥ 1).
    let pending = Cell::new(0.0f64);
    scroll.connect_scroll(move |c, _, dy| {
        if !c.current_event_state().contains(gtk::gdk::ModifierType::CONTROL_MASK) || dy == 0.0 {
            return gtk::glib::Propagation::Proceed;
        }
        let total = pending.get() + dy;
        let step = if total <= -1.0 {
            1
        } else if total >= 1.0 {
            -1
        } else {
            0
        };
        pending.set(if step == 0 { total } else { 0.0 });
        if step != 0
            && let Some(inner) = weak.upgrade()
        {
            zoom_active(&inner, step);
        }
        gtk::glib::Propagation::Stop
    });
    inner.window.add_controller(scroll);
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    let weak = Rc::downgrade(inner);
    keys.connect_key_released(move |_, key, _, _| {
        if matches!(key, gtk::gdk::Key::Control_L | gtk::gdk::Key::Control_R)
            && let Some(inner) = weak.upgrade()
        {
            inner.tab_cycle.replace(None);
        }
    });
    inner.window.add_controller(keys);
}

#[derive(Clone, Copy)]
enum ActiveOp {
    Close,
    TogglePin,
    Undo,
}

/// A dialog (profile form) is up: window shortcuts must not act on what is under it.
fn modal_open(inner: &Shared) -> bool {
    inner.profile_form.is_open()
}

fn handle_active(inner: &Shared, op: ActiveOp) {
    if modal_open(inner) {
        return;
    }
    if let ActiveOp::Undo = op {
        undo(inner);
        return;
    }
    let Some(id) = inner.sidebar.borrow().active() else {
        return;
    };
    match op {
        ActiveOp::Close => handle(inner, SidebarAction::Close(id)),
        ActiveOp::TogglePin => {
            let pinned = inner.sidebar.borrow().pins().contains(&id);
            handle(
                inner,
                if pinned {
                    SidebarAction::Unpin(id)
                } else {
                    SidebarAction::Pin(id)
                },
            );
        }
        ActiveOp::Undo => {}
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "pre-guardrail baseline; split when this function is next changed"
)]
fn handle(inner: &Shared, action: SidebarAction) {
    if modal_open(inner) {
        return;
    }
    let incognito = inner.kind == WindowKind::Incognito;
    match action {
        SidebarAction::Activate(id) => {
            inner.sidebar.borrow_mut().activate(id);
        }
        SidebarAction::Close(id) => {
            inner.net_log.borrow_mut().remove(&id);
            inner.agent_tabs.borrow_mut().remove(&id);
            if inner.sidebar.borrow_mut().close(id) {
                drop_view(inner, id);
                toast(inner, "Aba fechada");
            }
        }
        // Incognito keeps no pins or folders (spec §6.8).
        SidebarAction::Pin(_)
        | SidebarAction::Move(_, crate::model::Place::Pin(_) | crate::model::Place::Folder(..))
            if incognito =>
        {
            return;
        }
        SidebarAction::Pin(id) => {
            if inner.sidebar.borrow_mut().pin(id) {
                toast(inner, "Aba fixada");
            }
        }
        SidebarAction::Unpin(id) => {
            if inner.sidebar.borrow_mut().unpin(id) {
                toast(inner, "Desafixada — voltou para as abas");
            }
        }
        SidebarAction::ToggleFolder(id) => {
            inner.sidebar.borrow_mut().toggle_folder(id);
            let open = inner.sidebar.borrow().folders().iter().any(|f| f.id == id && f.open);
            // Animate in place instead of rebuilding the sidebar (which would jump).
            if inner.sidebar_view.animate_folder(id, open) {
                schedule_save(inner);
                return;
            }
        }
        SidebarAction::ShowFolder(id) => {
            inner
                .sidebar_view
                .show_folder_tabs(id, &inner.sidebar.borrow(), &inner.icons.borrow());
            return;
        }
        SidebarAction::ClearLoose => {
            let removed: Vec<TabId> = inner.sidebar.borrow().loose().to_vec();
            let n = inner.sidebar.borrow_mut().clear_loose();
            for id in removed {
                drop_view(inner, id);
            }
            if n > 0 {
                toast(
                    inner,
                    &if n == 1 {
                        "1 aba arquivada".to_string()
                    } else {
                        format!("{n} abas arquivadas")
                    },
                );
            }
        }
        SidebarAction::NewTab => {
            let from = inner.sidebar_view.new_tab_anchor();
            inner.palette.open(PaletteMode::NewTab, "", from.as_ref());
            return;
        }
        SidebarAction::OpenAddress => {
            let current = active_url(inner).unwrap_or_default();
            let from = inner.sidebar_view.address_anchor();
            inner.palette.open(PaletteMode::EditCurrent, &current, from.as_ref());
            return;
        }
        SidebarAction::Back => {
            if let Some(v) = active_view(inner) {
                v.go_back();
            }
        }
        SidebarAction::Forward => {
            if let Some(v) = active_view(inner) {
                v.go_forward();
            }
        }
        SidebarAction::Move(id, place) => {
            if inner.sidebar.borrow_mut().move_tab(id, place) {
                toast(inner, "Aba movida");
            }
        }
        SidebarAction::ContextMenu(target, x, y) => {
            show_menu(inner, target, x, y);
            return;
        }
        SidebarAction::ToggleFold => {
            toggle_fold(inner);
            return;
        }
        SidebarAction::ProfileMenu => {
            let current = inner.profile.borrow().id.clone();
            inner.profile_menu.open(&inner.profiles.borrow(), &current);
            return;
        }
    }
    refresh(inner);
}

fn menu_item(label: &str, action: &str, target: gtk::glib::Variant, accel: Option<&str>) -> gtk::gio::MenuItem {
    let item = gtk::gio::MenuItem::new(Some(label), None);
    item.set_action_and_target_value(Some(action), Some(&target));
    if let Some(a) = accel {
        item.set_attribute_value("accel", Some(&a.to_variant()));
    }
    item
}

/// Right-click menu for a tab, pin or folder.
#[expect(
    clippy::too_many_lines,
    reason = "pre-guardrail baseline; split when this function is next changed"
)]
fn show_menu(inner: &Shared, target: MenuTarget, x: f64, y: f64) {
    use gtk::glib::variant::ToVariant;
    let menu = gtk::gio::Menu::new();
    let s = inner.sidebar.borrow();
    match target {
        MenuTarget::Tab(id) | MenuTarget::Pin(id) => {
            let v = id.0.to_variant();
            let pinned = s.pins().contains(&id);
            let in_folder = s.folders().iter().any(|f| f.tabs.contains(&id));
            let top = gtk::gio::Menu::new();
            if inner.kind == WindowKind::Incognito {
                // No pins or folders here.
            } else if pinned {
                top.append_item(&menu_item("Desafixar", "cesar.unpin", v.clone(), Some("<Control>d")));
            } else {
                top.append_item(&menu_item("Fixar", "cesar.pin", v.clone(), Some("<Control>d")));
                top.append_item(&menu_item(
                    "Nova pasta com esta aba",
                    "cesar.new-folder",
                    v.clone(),
                    None,
                ));
                let folders: Vec<_> = s.folders().iter().filter(|f| !f.tabs.contains(&id)).collect();
                if !folders.is_empty() {
                    let sub = gtk::gio::Menu::new();
                    for f in folders {
                        sub.append_item(&menu_item(
                            &f.name,
                            "cesar.move-to-folder",
                            (id.0, f.id.0).to_variant(),
                            None,
                        ));
                    }
                    sub.append_item(&menu_item("Nova pasta…", "cesar.new-folder", v.clone(), None));
                    top.append_submenu(Some("Mover para pasta"), &sub);
                }
                if in_folder {
                    top.append_item(&menu_item(
                        "Tirar da pasta",
                        "cesar.remove-from-folder",
                        v.clone(),
                        None,
                    ));
                }
            }
            menu.append_section(None, &top);
            let mid = gtk::gio::Menu::new();
            mid.append_item(&menu_item(
                "Copiar endereço",
                "cesar.copy-url",
                v.clone(),
                Some("<Control><Shift>c"),
            ));
            mid.append_item(&menu_item("Recarregar", "cesar.reload", v.clone(), Some("<Control>r")));
            menu.append_section(None, &mid);
            let end = gtk::gio::Menu::new();
            end.append_item(&menu_item("Fechar", "cesar.close", v.clone(), Some("<Control>w")));
            if s.loose().contains(&id) && s.loose().len() > 1 {
                end.append_item(&menu_item("Fechar as outras abas", "cesar.close-others", v, None));
            }
            menu.append_section(None, &end);
        }
        MenuTarget::Folder(fid) => {
            let v = fid.0.to_variant();
            let open = s.folders().iter().any(|f| f.id == fid && f.open);
            menu.append_item(&menu_item("Renomear…", "cesar.rename-folder", v.clone(), None));
            menu.append_item(&menu_item(
                if open { "Fechar pasta" } else { "Abrir pasta" },
                "cesar.toggle-folder",
                v.clone(),
                None,
            ));
            menu.append_item(&menu_item(
                "Apagar pasta (as abas voltam para a lista)",
                "cesar.delete-folder",
                v,
                None,
            ));
        }
    }
    drop(s);
    if let Some(old) = inner.menu.take() {
        old.unparent();
    }
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_parent(inner.sidebar_view.widget());
    popover.set_has_arrow(false);
    popover.set_halign(gtk::Align::Start);
    popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    popover.popup();
    inner.menu.replace(Some(popover));
}

/// Actions behind the right-click menus (`cesar.*`, tab/folder id as parameter).
#[expect(
    clippy::too_many_lines,
    reason = "pre-guardrail baseline; split when this function is next changed"
)]
fn install_menu_actions(inner: &Shared) {
    let group = gtk::gio::SimpleActionGroup::new();
    let tab_action = |name: &str, run: fn(&Shared, TabId)| {
        let action = gtk::gio::SimpleAction::new(name, Some(gtk::glib::VariantTy::UINT64));
        let weak = Rc::downgrade(inner);
        action.connect_activate(move |_, param| {
            if let (Some(inner), Some(id)) = (weak.upgrade(), param.and_then(gtk::glib::Variant::get::<u64>)) {
                run(&inner, TabId(id));
            }
        });
        group.add_action(&action);
    };
    tab_action("pin", |i, id| handle(i, SidebarAction::Pin(id)));
    tab_action("unpin", |i, id| handle(i, SidebarAction::Unpin(id)));
    tab_action("close", |i, id| handle(i, SidebarAction::Close(id)));
    tab_action("close-others", |i, id| {
        let before: Vec<TabId> = i.sidebar.borrow().loose().to_vec();
        let n = i.sidebar.borrow_mut().close_others(id);
        for t in before.into_iter().filter(|t| *t != id) {
            drop_view(i, t);
        }
        if n > 0 {
            toast(
                i,
                &if n == 1 {
                    "1 aba arquivada".to_string()
                } else {
                    format!("{n} abas arquivadas")
                },
            );
        }
        refresh(i);
    });
    tab_action("copy-url", |i, id| {
        let url = i.sidebar.borrow().tab(id).map(|t| t.url.clone());
        if let Some(url) = url {
            i.window.clipboard().set_text(&url);
            toast_plain(i, "Endereço copiado");
        }
    });
    tab_action("reload", |i, id| {
        if let Some(view) = i.engine.borrow().view(id) {
            view.reload();
        }
    });
    tab_action("new-folder", |i, id| {
        let folder = i.sidebar.borrow_mut().create_folder_with(id, "Nova pasta");
        refresh(i);
        // Quick-create: name it right away in a field growing from the new folder.
        if let Some(f) = folder {
            ask_folder_name(i, f, "Nova pasta");
        }
    });
    tab_action("remove-from-folder", |i, id| {
        if i.sidebar.borrow_mut().move_to_loose(id) {
            toast_plain(i, "Tirada da pasta");
        }
        refresh(i);
    });
    let folder_action = |name: &str, run: fn(&Shared, FolderId)| {
        let action = gtk::gio::SimpleAction::new(name, Some(gtk::glib::VariantTy::UINT64));
        let weak = Rc::downgrade(inner);
        action.connect_activate(move |_, param| {
            if let (Some(inner), Some(id)) = (weak.upgrade(), param.and_then(gtk::glib::Variant::get::<u64>)) {
                run(&inner, FolderId(id));
            }
        });
        group.add_action(&action);
    };
    folder_action("toggle-folder", |i, id| handle(i, SidebarAction::ToggleFolder(id)));
    folder_action("rename-folder", |i, id| {
        let current = i
            .sidebar
            .borrow()
            .folders()
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.name.clone());
        if let Some(name) = current {
            ask_folder_name(i, id, &name);
        }
    });
    folder_action("delete-folder", |i, id| {
        if i.sidebar.borrow_mut().delete_folder(id) {
            toast(i, "Pasta apagada — as abas voltaram para a lista");
        }
        refresh(i);
    });
    let move_action = gtk::gio::SimpleAction::new(
        "move-to-folder",
        Some(&<(u64, u64) as gtk::glib::variant::StaticVariantType>::static_variant_type()),
    );
    let weak = Rc::downgrade(inner);
    move_action.connect_activate(move |_, param| {
        if let (Some(inner), Some((tab, folder))) =
            (weak.upgrade(), param.and_then(gtk::glib::Variant::get::<(u64, u64)>))
        {
            if inner.sidebar.borrow_mut().move_to_folder(TabId(tab), FolderId(folder)) {
                let name = inner
                    .sidebar
                    .borrow()
                    .folders()
                    .iter()
                    .find(|f| f.id == FolderId(folder))
                    .map(|f| f.name.clone());
                toast_plain(&inner, &format!("Movida para “{}”", name.unwrap_or_default()));
            }
            refresh(&inner);
        }
    });
    group.add_action(&move_action);
    inner.window.insert_action_group("cesar", Some(&group));
}

fn update_load_bar(inner: &Shared) {
    match active_view(inner) {
        Some(v) if v.is_loading() => {
            inner.load_bar.set_fraction(v.estimated_load_progress().max(0.05));
            inner.load_bar.set_visible(true);
        }
        _ => inner.load_bar.set_visible(false),
    }
}

/// Rename field for a folder; an empty name keeps the current one.
fn ask_folder_name(inner: &Shared, id: FolderId, current: &str) {
    let weak = Rc::downgrade(inner);
    inner.sidebar_view.show_rename(id, current, move |name| {
        if let Some(inner) = weak.upgrade()
            && inner.sidebar.borrow_mut().rename_folder(id, &name)
        {
            refresh(&inner);
        }
    });
}

/// Rows for the palette: commands, or the ranked search (address/web, tabs, history).
#[expect(
    clippy::too_many_lines,
    reason = "pre-guardrail baseline; split when this function is next changed"
)]
fn palette_items(inner: &Shared, mode: PaletteMode, query: &str) -> Vec<PaletteItem> {
    if mode == PaletteMode::Commands {
        return crate::commands::filter(query)
            .into_iter()
            .map(|c| PaletteItem {
                title: c.label.to_string(),
                detail: c.shortcut.to_string(),
                section: None,
                icon: None,
                pick: PalettePick::Command(c.id),
            })
            .collect();
    }
    let s = inner.sidebar.borrow();
    let recent = s.recent_order();
    let titles: Vec<(TabId, String, String)> = recent
        .iter()
        .filter_map(|&id| s.tab(id).map(|t| (id, t.display_title(), t.url.clone())))
        .collect();
    let hits: Vec<crate::search::TabHit> = titles
        .iter()
        .map(|(id, t, u)| crate::search::TabHit {
            id: *id,
            title: t,
            url: u,
        })
        .collect();
    let history = if query.trim().is_empty() {
        Vec::new()
    } else {
        inner
            .store
            .borrow()
            .as_ref()
            .and_then(|st| st.search_history(query.trim(), 20).ok())
            .unwrap_or_default()
    };
    let icons = inner.icons.borrow();
    let mut last_section: Option<&'static str> = None;
    let engine = inner.profile.borrow().engine;
    crate::search::rank(query, &hits, &history, engine)
        .into_iter()
        .map(|row| {
            let (title, detail, section, icon, pick) = match row {
                crate::search::SearchRow::Open(url) => {
                    (format!("Abrir {url}"), String::new(), None, None, PalettePick::Url(url))
                }
                crate::search::SearchRow::Web { query, url } => (
                    format!("Pesquisar “{query}”"),
                    engine.label().to_string(),
                    None,
                    None,
                    PalettePick::Url(url),
                ),
                crate::search::SearchRow::Tab(id) => {
                    let (t, u) = titles
                        .iter()
                        .find(|(i, _, _)| *i == id)
                        .map_or_default(|(_, t, u)| (t.clone(), u.clone()));
                    (
                        t,
                        host_of_url(&u),
                        Some("Abas abertas"),
                        icons.get(&id).cloned(),
                        PalettePick::Tab(id),
                    )
                }
                crate::search::SearchRow::History { url, title } => {
                    let t = if title.trim().is_empty() { url.clone() } else { title };
                    (t, host_of_url(&url), Some("Histórico"), None, PalettePick::Url(url))
                }
            };
            let section = match section {
                Some(sec) if last_section != Some(sec) => {
                    last_section = Some(sec);
                    Some(sec)
                }
                _ => None,
            };
            PaletteItem {
                title,
                detail,
                section,
                icon,
                pick,
            }
        })
        .collect()
}

fn host_of_url(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_default()
}

fn on_palette_pick(inner: &Shared, mode: PaletteMode, pick: PalettePick) {
    match pick {
        PalettePick::Tab(id) => handle(inner, SidebarAction::Activate(id)),
        PalettePick::Url(url) => {
            let active = inner.sidebar.borrow().active();
            match (mode, active) {
                (PaletteMode::EditCurrent, Some(id)) => {
                    inner.sidebar.borrow_mut().set_url(id, &url);
                    if let Some(view) = active_view(inner) {
                        view.load_uri(&url);
                    }
                }
                _ => {
                    inner.sidebar.borrow_mut().new_tab(&url);
                }
            }
            refresh(inner);
        }
        PalettePick::Command(c) => run_command(inner, c),
    }
    // A pick that shows a page gives that page the keyboard.
    if let Some(view) = active_view(inner) {
        view.grab_focus();
    }
}

fn run_command(inner: &Shared, command: crate::commands::CommandId) {
    use crate::commands::CommandId as C;
    match command {
        C::NewTab => handle(inner, SidebarAction::NewTab),
        C::EditAddress => handle(inner, SidebarAction::OpenAddress),
        C::ToggleFold => handle(inner, SidebarAction::ToggleFold),
        C::ReopenClosed => handle_active(inner, ActiveOp::Undo),
        C::ClearLoose => handle(inner, SidebarAction::ClearLoose),
        C::History => toggle_history(inner),
        C::ZoomIn => zoom_active(inner, 1),
        C::ZoomOut => zoom_active(inner, -1),
        C::ZoomReset => zoom_active(inner, 0),
        C::Reload => reload_active(inner),
        C::CopyUrl => copy_active_url(inner),
        C::Inspector => toggle_inspector(inner),
        C::PinToggle => handle_active(inner, ActiveOp::TogglePin),
        C::CloseTab => handle_active(inner, ActiveOp::Close),
    }
}

/// Zoom in (`dir > 0`), out (`dir < 0`) or back to 100% (`0`) for the active page,
/// remembered for its site.
fn zoom_active(inner: &Shared, dir: i32) {
    let Some(view) = active_view(inner) else { return };
    let level = if dir == 0 {
        1.0
    } else {
        crate::zoom::step(view.zoom_level(), dir)
    };
    view.set_zoom_level(level);
    if let Some(site) = view.uri().and_then(|u| site_key(&u))
        && let Some(store) = inner.store.borrow_mut().as_mut()
    {
        let _ = store.set_zoom(&site, level);
    }
    show_zoom_toast(inner, level);
}

/// History panel (Ctrl+Y).
fn toggle_history(inner: &Shared) {
    if inner.history_panel.is_open() {
        inner.history_panel.hide();
    } else {
        inner.history_panel.show();
    }
}

/// Opens (or closes) the Web Inspector of the active page.
fn toggle_inspector(inner: &Shared) {
    let Some(inspector) = active_view(inner).and_then(|v| v.inspector()) else {
        return;
    };
    if inspector.is_attached() || inspector.web_view().is_some_and(|w| w.is_visible()) {
        inspector.close();
    } else {
        inspector.show();
    }
}

fn reload_active(inner: &Shared) {
    if let Some(view) = active_view(inner) {
        view.reload();
    }
}

fn copy_active_url(inner: &Shared) {
    if let Some(url) = active_url(inner) {
        inner.window.clipboard().set_text(&url);
        toast_plain(inner, "Endereço copiado");
    }
}

/// "Zoom N%": updates the visible zoom toast in place instead of stacking a new one.
fn show_zoom_toast(inner: &Shared, level: f64) {
    let text = format!("Zoom {}%", crate::zoom::percent(level));
    if let Some(t) = inner.zoom_toast.borrow().as_ref() {
        t.set_title(&text);
        return;
    }
    if let Some(old) = inner.current_toast.take() {
        old.dismiss();
    }
    let t = adw::Toast::builder().title(&text).timeout(TOAST_SECONDS).build();
    let weak = Rc::downgrade(inner);
    t.connect_dismissed(move |_| {
        if let Some(inner) = weak.upgrade() {
            inner.zoom_toast.replace(None);
        }
    });
    inner.toasts.add_toast(t.clone());
    inner.current_toast.replace(Some(t.clone()));
    inner.zoom_toast.replace(Some(t));
}

/// A toast without an undo button.
fn toast_plain(inner: &Shared, text: &str) {
    if let Some(old) = inner.current_toast.take() {
        old.dismiss();
    }
    let t = adw::Toast::builder().title(text).timeout(TOAST_SECONDS).build();
    inner.toasts.add_toast(t.clone());
    inner.current_toast.replace(Some(t));
}

/// Ctrl+Tab / Ctrl+Shift+Tab: moves through tabs by most recent use while Ctrl is held.
fn cycle_recent(inner: &Shared, step: isize) {
    let target = {
        let mut cycle = inner.tab_cycle.borrow_mut();
        if cycle.is_none() {
            let order = inner.sidebar.borrow().recent_order();
            if order.len() < 2 {
                return;
            }
            *cycle = Some((order, 0));
        }
        let Some((order, pos)) = cycle.as_mut() else { return };
        *pos = (*pos as isize + step).rem_euclid(order.len() as isize) as usize;
        order[*pos]
    };
    inner.sidebar.borrow_mut().activate(target);
    refresh(inner);
}

fn undo(inner: &Shared) {
    if inner.sidebar.borrow_mut().undo() {
        refresh(inner);
    }
}

/// Shows a toast for the action just taken. Its *Desfazer* undoes only that action,
/// and any older toast is dismissed (its action can no longer be undone).
fn toast(inner: &Shared, text: &str) {
    if let Some(old) = inner.current_toast.take() {
        old.dismiss();
    }
    let token = inner.sidebar.borrow().undo_token();
    let t = adw::Toast::builder()
        .title(text)
        .button_label("Desfazer")
        .timeout(TOAST_SECONDS)
        .build();
    let weak = Rc::downgrade(inner);
    t.connect_button_clicked(move |_| {
        if let Some(inner) = weak.upgrade()
            && inner.sidebar.borrow_mut().undo_if(token)
        {
            refresh(&inner);
        }
    });
    inner.toasts.add_toast(t.clone());
    inner.current_toast.replace(Some(t));
}

fn drop_view(inner: &Shared, id: TabId) {
    if let Some(view) = inner.engine.borrow_mut().drop_view(id) {
        unparent_view(inner, &view);
    }
}

/// Takes a page out of the stack or the backstage, wherever it is.
fn unparent_view(inner: &Shared, view: &webkit6::WebView) {
    match view.parent() {
        Some(p) if p == *inner.stack.upcast_ref::<gtk::Widget>() => inner.stack.remove(view),
        Some(p) if p == *inner.backstage.upcast_ref::<gtk::Widget>() => inner.backstage.remove_overlay(view),
        _ => {}
    }
}

fn active_view(inner: &Shared) -> Option<webkit6::WebView> {
    inner
        .stack
        .visible_child()
        .and_then(|w| w.downcast::<webkit6::WebView>().ok())
}

fn active_url(inner: &Shared) -> Option<String> {
    let s = inner.sidebar.borrow();
    s.active().and_then(|id| s.tab(id).map(|t| t.url.clone()))
}

/// Shows the active tab's page (creating its WebView on first show) and redraws the sidebar.
fn refresh(inner: &Shared) {
    show_active(inner);
    render_sidebar(inner);
    schedule_save(inner);
}

/// Saves the session `SAVE_DEBOUNCE_MS` after the last change.
fn schedule_save(inner: &Shared) {
    if let Some(id) = inner.save_source.take() {
        id.remove();
    }
    let weak = Rc::downgrade(inner);
    let id = gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(SAVE_DEBOUNCE_MS), move || {
        if let Some(inner) = weak.upgrade() {
            inner.save_source.take(); // this source has fired; don't remove it again
            save_now(&inner);
        }
    });
    inner.save_source.replace(Some(id));
}

/// Saves immediately. Failures are logged, never fatal.
fn save_now(inner: &Shared) {
    if let Some(id) = inner.save_source.take() {
        id.remove();
    }
    if let Some(store) = inner.store.borrow_mut().as_mut()
        && let Err(e) = store.save(&inner.sidebar.borrow())
    {
        gtk::glib::g_warning!("cesar", "cannot save session: {e:?}");
    }
}

fn show_active(inner: &Shared) {
    let target = {
        let s = inner.sidebar.borrow();
        s.active().and_then(|id| s.tab(id).map(|t| (id, t.url.clone())))
    };
    let Some((id, url)) = target else {
        update_agent_chrome(inner);
        inner.stack.set_visible_child_name(EMPTY_PAGE);
        inner.load_bar.set_visible(false);
        return;
    };
    let fresh = !inner.engine.borrow().has_view(id);
    let view = inner.engine.borrow_mut().show(id, &url);
    if fresh {
        connect_view(inner, id, &view);
        apply_site_zoom(inner, &view, &url);
    }
    if view.parent().as_ref() != Some(inner.stack.upcast_ref::<gtk::Widget>()) {
        unparent_view(inner, &view); // back from the backstage
        inner.stack.add_named(&view, Some(&format!("tab-{}", id.0)));
    }
    inner.stack.set_visible_child(&view);
    update_load_bar(inner);
    update_agent_chrome(inner);
    inner.last_used.borrow_mut().insert(id, std::time::Instant::now());
    sleep_idle_tabs(inner);
}

/// Uses a (re)compiled content-blocker filter for new pages and the pages already open.
fn apply_filter(inner: &Shared, filter: webkit6::UserContentFilter) {
    inner.filter.replace(Some(filter.clone()));
    let engine = inner.engine.borrow();
    engine.factory().set_filter(filter.clone());
    let on = engine.factory().blocking();
    for id in engine.ids() {
        if let Some(ucm) = engine
            .view(id)
            .and_then(webkit6::prelude::WebViewExt::user_content_manager)
        {
            ucm.remove_all_filters();
            if on {
                ucm.add_filter(&filter);
            }
        }
    }
}

/// Switches the window to another profile: saves the current session, drops every
/// page, then loads the profile's own store, session (cookies, cache), tabs and colour.
fn switch_profile(inner: &Shared, id: &str) {
    if inner.profile.borrow().id == id {
        return;
    }
    let Some(profile) = inner.profiles.borrow().get(id).cloned() else {
        return;
    };
    save_now(inner);
    if let Some(t) = inner.current_toast.take() {
        t.dismiss();
    }
    inner.palette.close();
    inner.history_panel.hide();
    inner.generation.set(inner.generation.get() + 1);
    // Collect first: `drop_view` borrows the engine mutably.
    let open: Vec<TabId> = inner.engine.borrow().ids();
    for tab in open {
        drop_view(inner, tab);
    }
    let (paths, store, sidebar) = open_profile(&profile.id);
    let store_failed = store.is_none();
    let factory = WebKitFactory::new(&paths);
    factory.set_blocking(profile.block != BlockLevel::Off);
    if let Some(f) = inner.filter.borrow().as_ref() {
        factory.set_filter(f.clone());
    }
    inner.engine.replace(Engine::new(factory));
    inner.store.replace(store);
    inner.sidebar.replace(sidebar);
    inner.icons.borrow_mut().clear();
    inner.icons_requested.borrow_mut().clear();
    inner.icon_sites.borrow_mut().clear();
    inner.last_used.borrow_mut().clear();
    inner.tab_cycle.replace(None);
    inner.profile.replace(profile.clone());
    {
        let mut profiles = inner.profiles.borrow_mut();
        profiles.last.clone_from(&profile.id);
        let _ = profiles.save(&profiles_file());
    }
    apply_accent(inner);
    refresh(inner);
    if store_failed {
        toast_plain(
            inner,
            "Não foi possível abrir os dados do perfil · abas e histórico não serão salvos",
        );
    }
}

fn profile_pick(inner: &Shared, pick: ProfilePick) {
    match pick {
        ProfilePick::Switch(id) => {
            if id != inner.profile.borrow().id {
                switch_profile(inner, &id);
            }
        }
        ProfilePick::Create(name) => {
            inner
                .profile_form
                .open_create(&name, &inner.sidebar_view.profile_anchor());
        }
        ProfilePick::Edit(id) => {
            let (profile, can_delete) = {
                let profiles = inner.profiles.borrow();
                (profiles.get(&id).cloned(), profiles.list.len() > 1)
            };
            if let Some(p) = profile {
                inner
                    .profile_form
                    .open_edit(&p, can_delete, &inner.sidebar_view.profile_anchor());
            }
        }
        ProfilePick::Incognito => open_incognito(inner),
    }
}

/// A new incognito window each time (never reused).
fn open_incognito(inner: &Shared) {
    if modal_open(inner) {
        return;
    }
    if let Some(app) = inner.window.application().and_downcast::<adw::Application>() {
        let seed = Seed {
            profile: inner.profile.borrow().clone(),
            filter: inner.filter.borrow().clone(),
        };
        build(&app, WindowKind::Incognito, Some(seed)).present();
    }
}

fn form_done(inner: &Shared, result: FormResult) {
    match result {
        FormResult::Create(v) => {
            let id = {
                let mut profiles = inner.profiles.borrow_mut();
                let id = profiles.create(&v.name, &v.color, v.engine, v.block);
                let _ = profiles.save(&profiles_file());
                id
            };
            if let Some(id) = id {
                // A deleted profile with the same name may have left data behind: a new
                // profile starts empty.
                if let Ok(paths) = profile_paths(&gtk::glib::user_data_dir(), &gtk::glib::user_cache_dir(), &id) {
                    remove_profile_dirs(&paths);
                }
                switch_profile(inner, &id);
                toast_plain(inner, &format!("Perfil “{}” criado", v.name));
            }
        }
        FormResult::Save(id, v) => {
            let updated = {
                let mut profiles = inner.profiles.borrow_mut();
                let ok = profiles.update(&id, &v.name, &v.color, v.engine, v.block);
                let _ = profiles.save(&profiles_file());
                ok.then(|| profiles.get(&id).cloned()).flatten()
            };
            if updated.is_none() {
                toast_plain(inner, "Não foi possível salvar o perfil");
                return;
            }
            if let Some(p) = updated.filter(|p| p.id == inner.profile.borrow().id) {
                let blocking = p.block != BlockLevel::Off;
                inner.profile.replace(p);
                inner.engine.borrow().factory().set_blocking(blocking);
                let filter = inner.filter.borrow().clone();
                if let Some(f) = filter {
                    apply_filter(inner, f);
                }
                apply_accent(inner);
                refresh(inner);
            }
            toast_plain(inner, "Perfil salvo");
        }
        FormResult::Delete(id) => {
            // Leave the profile first: its pages and network session must be gone
            // before its folders are deleted.
            if inner.profile.borrow().id == id {
                let other = inner
                    .profiles
                    .borrow()
                    .list
                    .iter()
                    .find(|p| p.id != id)
                    .map(|p| p.id.clone());
                match other {
                    Some(o) => switch_profile(inner, &o),
                    None => return,
                }
            }
            let deleted = {
                let mut profiles = inner.profiles.borrow_mut();
                let ok = profiles.delete(&id).is_some();
                let _ = profiles.save(&profiles_file());
                ok
            };
            if deleted {
                if let Ok(paths) = profile_paths(&gtk::glib::user_data_dir(), &gtk::glib::user_cache_dir(), &id) {
                    // WebKit closes the old network session asynchronously and may still
                    // flush cookies/storage: delete after it settles, off the UI thread.
                    gtk::glib::timeout_add_seconds_local_once(PROFILE_DELETE_DELAY_S, move || {
                        std::thread::spawn(move || remove_profile_dirs(&paths));
                    });
                }
                toast_plain(inner, "Perfil apagado");
            }
        }
    }
}

/// Paints the profile colour on the sidebar accents and the load bar.
fn apply_accent(inner: &Shared) {
    if inner.kind == WindowKind::Agent {
        inner
            .sidebar_view
            .set_accent(gtk::gdk::RGBA::parse(AGENT_PURPLE).unwrap_or_else(|_| accent()));
        return;
    }
    if inner.kind == WindowKind::Incognito {
        return;
    }
    inner.sidebar_view.set_profile_name(&inner.profile.borrow().name);
    let color = inner.profile.borrow().color.clone();
    if let Ok(rgba) = gtk::gdk::RGBA::parse(&color) {
        inner.sidebar_view.set_accent(rgba);
    }
    inner.accent_css.load_from_string(&format!(
        "window.cesar:not(.incognito):not(.agent) progressbar.load-bar > trough > progress {{ background-color: {color}; }}\n\
         window.cesar:not(.incognito):not(.agent) .folder-icon {{ color: {color}; }}\n\
         window.cesar:not(.incognito):not(.agent) .drop-target {{ box-shadow: inset 0 2px 0 0 {color}; }}"
    ));
}

/// Unloads the pages of idle tabs (see `SleepPolicy`); they reload when shown again.
fn sleep_idle_tabs(inner: &Shared) {
    let active = inner.sidebar.borrow().active();
    // The agent's working tab keeps its page (typed values, refs) between calls.
    let agent_tab = inner.agent_current.get();
    let now = std::time::Instant::now();
    let awake: Vec<AwakeTab> = {
        let engine = inner.engine.borrow();
        let last_used = inner.last_used.borrow();
        engine
            .ids()
            .into_iter()
            .map(|id| AwakeTab {
                id,
                last_used: last_used.get(&id).copied().unwrap_or(now),
                playing_audio: engine
                    .view(id)
                    .is_some_and(webkit6::prelude::WebViewExt::is_playing_audio),
            })
            .collect()
    };
    for id in tabs_to_sleep(&SleepPolicy::default(), now, &awake, active)
        .into_iter()
        .filter(|id| Some(*id) != agent_tab)
    {
        drop_view(inner, id);
        inner.last_used.borrow_mut().remove(&id);
    }
}

/// The page is still the one shown for `id` in this window's current profile (a dropped
/// view may emit late signals; tab ids repeat across profiles).
fn owns(inner: &Shared, id: TabId, view: &webkit6::WebView) -> bool {
    inner.engine.borrow().view(id) == Some(view)
}

#[expect(
    clippy::too_many_lines,
    reason = "pre-guardrail baseline; split when this function is next changed"
)]
fn connect_view(inner: &Shared, id: TabId, view: &webkit6::WebView) {
    if inner.kind == WindowKind::Agent {
        log_requests(inner, id, view);
    }
    let weak = Rc::downgrade(inner);
    view.connect_title_notify(move |v| {
        if let Some(inner) = weak.upgrade()
            && owns(&inner, id, v)
        {
            let changed = inner.sidebar.borrow_mut().set_title(id, &v.title().unwrap_or_default());
            if changed {
                request_render(&inner);
                schedule_save(&inner);
            }
        }
    });
    let weak = Rc::downgrade(inner);
    view.connect_uri_notify(move |v| {
        if let Some(inner) = weak.upgrade()
            && owns(&inner, id, v)
        {
            let changed = v.uri().is_some_and(|uri| inner.sidebar.borrow_mut().set_url(id, &uri));
            if changed {
                forget_icon_if_site_changed(&inner, id, v.uri().and_then(|u| site_key(&u)));
                if let Some(uri) = v.uri() {
                    apply_site_zoom(&inner, v, &uri);
                }
            }
            if changed {
                request_render(&inner);
                schedule_save(&inner);
            }
        }
    });
    // A page process that crashed or passed its memory limit: drop the view; the tab
    // reloads now if it is the active one, otherwise when it is shown again.
    let weak = Rc::downgrade(inner);
    view.connect_web_process_terminated(move |v, reason| {
        if let Some(inner) = weak.upgrade()
            && owns(&inner, id, v)
        {
            gtk::glib::g_warning!("cesar", "page process of tab {} terminated: {reason:?}", id.0);
            drop_view(&inner, id);
            inner.last_used.borrow_mut().remove(&id);
            refresh(&inner);
        }
    });
    for notify in ["estimated-load-progress", "is-loading"] {
        let weak = Rc::downgrade(inner);
        view.connect_notify_local(Some(notify), move |v, _| {
            if let Some(inner) = weak.upgrade()
                && active_view(&inner).as_ref() == Some(v)
            {
                update_load_bar(&inner);
            }
        });
    }
    // Ctrl+click or middle click on a link: open it in a background tab.
    let weak = Rc::downgrade(inner);
    view.connect_decide_policy(move |_, decision, kind| {
        if kind != webkit6::PolicyDecisionType::NavigationAction {
            return false;
        }
        let Some(nav) = decision.downcast_ref::<webkit6::NavigationPolicyDecision>() else {
            return false;
        };
        let Some(action) = nav.navigation_action() else {
            return false;
        };
        // Agent window, a call in flight: a form submitted by page script (not through
        // the approved path) is blocked — the agent can't bypass the question.
        if let Some(inner) = weak.upgrade()
            && inner.kind == WindowKind::Agent
            && inner.agent_in_flight.get() > 0
            && matches!(
                action.navigation_type(),
                webkit6::NavigationType::FormSubmitted | webkit6::NavigationType::FormResubmitted
            )
            && !inner
                .agent_form_ok_until
                .get()
                .is_some_and(|t| std::time::Instant::now() < t)
        {
            let host = action
                .request()
                .and_then(|r| r.uri())
                .and_then(|u| url::Url::parse(&u).ok())
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_default();
            inner.agent_blocked_submit.replace(Some(host));
            decision.ignore();
            return true;
        }
        let ctrl = action.modifiers() & gtk::gdk::ModifierType::CONTROL_MASK.bits() != 0;
        let middle = action.mouse_button() == MIDDLE_BUTTON;
        if action.navigation_type() != webkit6::NavigationType::LinkClicked || !(ctrl || middle) {
            return false;
        }
        let (Some(inner), Some(uri)) = (weak.upgrade(), action.request().and_then(|r| r.uri())) else {
            return false;
        };
        decision.ignore();
        let id = inner.sidebar.borrow_mut().open_in_background(&uri);
        // The row slides in and glows: the tab opened without stealing focus.
        inner.sidebar_view.mark_arriving(id);
        request_render(&inner);
        schedule_save(&inner);
        true
    });
    // target=_blank, window.open, "open in new window": a new foreground tab whose page
    // stays related to its opener.
    let weak = Rc::downgrade(inner);
    view.connect_create(move |opener, action| {
        let inner = weak.upgrade()?;
        let uri = action.request().and_then(|r| r.uri()).map_or_default(|u| u.to_string());
        let id = inner.sidebar.borrow_mut().new_tab(&uri);
        let related = inner.engine.borrow().factory().create_related(opener);
        inner.engine.borrow_mut().adopt(id, related.clone());
        inner.stack.add_named(&related, Some(&format!("tab-{}", id.0)));
        connect_view(&inner, id, &related);
        let weak = Rc::downgrade(&inner);
        gtk::glib::idle_add_local_once(move || {
            if let Some(inner) = weak.upgrade() {
                refresh(&inner);
            }
        });
        Some(related.upcast())
    });
    let weak = Rc::downgrade(inner);
    view.connect_favicon_notify(move |v| {
        if let Some(inner) = weak.upgrade()
            && owns(&inner, id, v)
        {
            let site = v.uri().and_then(|u| site_key(&u));
            match v.favicon() {
                Some(texture) => {
                    inner.icons.borrow_mut().insert(id, texture);
                    inner.icon_sites.borrow_mut().insert(id, site);
                }
                // WebKit clears the favicon when a navigation starts; keep ours while
                // the tab stays on the same site.
                None => forget_icon_if_site_changed(&inner, id, site),
            }
            request_render(&inner);
        }
    });
    let weak = Rc::downgrade(inner);
    view.connect_load_changed(move |v, event| {
        let Some(inner) = weak.upgrade() else { return };
        if !owns(&inner, id, v) {
            return;
        }
        if event == webkit6::LoadEvent::Finished {
            record_visit(&inner, v);
        }
        // Only the active tab's back/forward state is shown.
        if active_view(&inner).as_ref() == Some(v) {
            request_render(&inner);
        }
    });
}

/// Adds the page to the profile's history (http/https only).
fn record_visit(inner: &Shared, view: &webkit6::WebView) {
    let Some(uri) = view.uri() else { return };
    if !(uri.starts_with("http://") || uri.starts_with("https://")) {
        return;
    }
    let title = view.title().map_or_default(|t| t.to_string());
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    if let Some(store) = inner.store.borrow_mut().as_mut()
        && let Err(e) = store.add_visit(&uri, &title, now)
    {
        gtk::glib::g_warning!("cesar", "cannot record visit: {e:?}");
    }
}

/// Applies the zoom saved for the page's site (100% when none).
fn apply_site_zoom(inner: &Shared, view: &webkit6::WebView, url: &str) {
    let level = site_key(url)
        .and_then(|site| {
            inner
                .store
                .borrow()
                .as_ref()
                .and_then(|st| st.zoom_for(&site).ok().flatten())
        })
        .unwrap_or(1.0);
    if (view.zoom_level() - level).abs() > 1e-9 {
        view.set_zoom_level(level);
    }
}

/// Folds or unfolds the sidebar with a width animation. Expanded content is shown while
/// the width changes (clipped), and swapped for the folded layout at the end of folding.
fn toggle_fold(inner: &Shared) {
    let folding = !inner.folded.get();
    let (from, to) = if folding {
        (SIDEBAR_WIDTH, SIDEBAR_WIDTH_FOLDED)
    } else {
        (SIDEBAR_WIDTH_FOLDED, SIDEBAR_WIDTH)
    };
    if !folding {
        inner.folded.set(false);
        inner.sidebar_view.set_animating(true);
        render_sidebar(inner);
    }
    inner.sidebar_view.animate_fold_icons(!folding);
    let weak = Rc::downgrade(inner);
    inner.sidebar_view.animate_width(from, to, move || {
        if let Some(inner) = weak.upgrade() {
            inner.sidebar_view.set_animating(false);
            inner.folded.set(folding);
            render_sidebar(&inner);
            if folding {
                inner.sidebar_view.fade_in();
            }
        }
    });
}

/// Drops a tab's favicon when it now shows another site, so the new site's icon is
/// looked up; on the same site the current icon stays.
fn forget_icon_if_site_changed(inner: &Shared, id: TabId, site: Option<String>) {
    let same = inner.icon_sites.borrow().get(&id).is_some_and(|known| *known == site);
    if !same {
        inner.icons.borrow_mut().remove(&id);
        inner.icon_sites.borrow_mut().remove(&id);
        inner.icons_requested.borrow_mut().remove(&id);
    }
}

/// Asks the favicon database (once per tab) for icons of tabs that have none yet,
/// e.g. restored tabs that are not loaded.
fn request_missing_icons(inner: &Shared) {
    let Some(db) = inner.engine.borrow().factory().favicon_database() else {
        return;
    };
    let wanted: Vec<(TabId, String)> = {
        let s = inner.sidebar.borrow();
        let icons = inner.icons.borrow();
        let mut asked = inner.icons_requested.borrow_mut();
        s.visual_order()
            .into_iter()
            .filter(|id| !icons.contains_key(id) && asked.insert(*id))
            .filter_map(|id| s.tab(id).map(|t| (id, t.url.clone())))
            .collect()
    };
    let generation = inner.generation.get();
    for (id, url) in wanted {
        let weak = Rc::downgrade(inner);
        let url_for_site = url.clone();
        db.favicon(&url, None::<&gtk::gio::Cancellable>, move |result| {
            if let (Some(inner), Ok(texture)) = (weak.upgrade(), result)
                && inner.generation.get() == generation
            {
                inner.icons.borrow_mut().insert(id, texture);
                inner.icon_sites.borrow_mut().insert(id, site_key(&url_for_site));
                request_render(&inner);
            }
        });
    }
}

/// Coalesces page-driven updates (title, URL, load state) into one redraw per idle.
fn request_render(inner: &Shared) {
    if inner.render_pending.replace(true) {
        return;
    }
    let weak = Rc::downgrade(inner);
    gtk::glib::idle_add_local_once(move || {
        if let Some(inner) = weak.upgrade() {
            inner.render_pending.set(false);
            render_sidebar(&inner);
        }
    });
}

fn render_sidebar(inner: &Shared) {
    let nav = match active_view(inner) {
        Some(v) => NavState {
            host: v
                .uri()
                .and_then(|u| url::Url::parse(&u).ok())
                .and_then(|u| u.host_str().map(str::to_string))
                .unwrap_or_default(),
            can_back: v.can_go_back(),
            can_forward: v.can_go_forward(),
        },
        None => NavState {
            host: String::new(),
            can_back: false,
            can_forward: false,
        },
    };
    request_missing_icons(inner);
    inner
        .sidebar_view
        .render(&inner.sidebar.borrow(), inner.folded.get(), &nav, &inner.icons.borrow());
}

// ---- Agent (MCP) -----------------------------------------------------------------

thread_local! {
    /// The open agent window, if any.
    static AGENT_WINDOW: RefCell<std::rc::Weak<Inner>> = const { RefCell::new(std::rc::Weak::new()) };
}

/// Exactly one reply per tool call: `send` consumes it, and dropping it unsent (the
/// agent window closed mid-call, a page went away) still answers with an error, so the
/// bridge never waits for nothing.
struct Done(Option<Box<dyn FnOnce(Reply)>>);

impl Done {
    fn new(f: impl FnOnce(Reply) + 'static) -> Done {
        Done(Some(Box::new(f)))
    }

    fn send(mut self, reply: Reply) {
        if let Some(f) = self.0.take() {
            f(reply);
        }
    }
}

impl Drop for Done {
    fn drop(&mut self) {
        if let Some(f) = self.0.take() {
            f(Reply::Err("A janela do agente foi fechada antes de terminar".into()));
        }
    }
}

const STOPPED: &str = "O usuário parou o agente no Cesar";

fn stopped(inner: &Shared) -> bool {
    inner.agent_bar.as_ref().is_some_and(AgentBar::is_stopped)
}

fn text_reply(t: impl Into<String>) -> Reply {
    Reply::Ok(vec![Content::text(t)])
}

/// `s` as a JavaScript string literal (JSON-quoted).
#[expect(clippy::expect_used, reason = "serializing a str to JSON cannot fail")]
fn js_string(s: &str) -> String {
    serde_json::to_string(s).expect("str serializes")
}

/// The agent window, opened (without stealing focus from a user window) if needed.
#[expect(
    clippy::expect_used,
    reason = "build() registers the agent window in AGENT_WINDOW before returning"
)]
fn agent_window(app: &adw::Application) -> Shared {
    if let Some(inner) = AGENT_WINDOW.with(|w| w.borrow().upgrade()) {
        return inner;
    }
    let window = build(app, WindowKind::Agent, None);
    // Never steal focus from what the user is doing: it waits in the taskbar.
    window.minimize();
    window.set_visible(true); // not present(): that would ask the compositor for focus
    AGENT_WINDOW
        .with(|w| w.borrow().upgrade())
        .expect("agent window registered itself")
}

/// Resolves `tab` (None = active tab) to a tab of the agent window.
fn agent_tab(inner: &Shared, tab: Option<u64>) -> Result<TabId, String> {
    let s = inner.sidebar.borrow();
    match tab {
        Some(n) => s
            .tab(TabId(n))
            .map(|t| t.id)
            .ok_or_else(|| format!("Aba {n} não existe na janela do agente")),
        None => inner
            .agent_current
            .get()
            .filter(|id| s.tab(*id).is_some())
            .or_else(|| s.active())
            .ok_or_else(|| "A janela do agente não tem aba aberta; use tab_open".to_string()),
    }
}

/// Runs one tool call from the agent socket; `done` gets exactly one reply.
#[expect(
    clippy::too_many_lines,
    reason = "pre-guardrail baseline; split when this function is next changed"
)]
pub(crate) fn agent_dispatch(app: &adw::Application, call: Call, reply: Box<dyn FnOnce(Reply)>) {
    let inner = agent_window(app);
    let done = working_until_done(&inner, Done(Some(reply)));
    if stopped(&inner) {
        done.send(Reply::Err(STOPPED.into()));
        return;
    }
    match call {
        Call::TabsList => {
            let s = inner.sidebar.borrow();
            let active = s.active();
            let current = inner.agent_current.get();
            let tabs: Vec<serde_json::Value> = s
                .visual_order()
                .into_iter()
                .filter_map(|id| s.tab(id))
                .map(|t| {
                    serde_json::json!({"id": t.id.0, "title": t.display_title(), "url": t.url, "active": active == Some(t.id), "agent": current == Some(t.id)})
                })
                .collect();
            done.send(text_reply(serde_json::Value::Array(tabs).to_string()));
        }
        Call::TabOpen { url } => {
            let engine = inner.profile.borrow().engine;
            let target = url
                .as_deref()
                .and_then(|u| crate::url_input::normalize_input(u, engine))
                .unwrap_or_else(|| "about:blank".into());
            if let Err(e) = agent_url_allowed(&target) {
                return done.send(Reply::Err(e));
            }
            // In the background: the user's visible tab stays as it is.
            let empty = inner.sidebar.borrow().active().is_none();
            let id = if empty {
                inner.sidebar.borrow_mut().new_tab(&target)
            } else {
                let id = inner.sidebar.borrow_mut().open_in_background(&target);
                inner.sidebar_view.mark_arriving(id);
                id
            };
            refresh(&inner);
            wait_load(&inner, id, done);
        }
        Call::TabClose { tab } => match agent_tab(&inner, Some(tab)) {
            Ok(id) => {
                handle(&inner, SidebarAction::Close(id));
                if inner.sidebar.borrow().tab(id).is_some() {
                    done.send(Reply::Err(format!("A aba {tab} não pôde ser fechada")));
                } else {
                    done.send(text_reply(format!("Aba {tab} fechada")));
                }
            }
            Err(e) => done.send(Reply::Err(e)),
        },
        Call::Navigate { tab, to } => {
            let view = match agent_tab(&inner, tab).map(|id| (id, agent_view(&inner, id))) {
                Ok((id, Some(v))) => (id, v),
                Ok((_, None)) => return done.send(Reply::Err("A aba não pôde ser carregada".into())),
                Err(e) => return done.send(Reply::Err(e)),
            };
            let (id, view) = view;
            match to {
                NavTarget::Url(u) => {
                    let engine = inner.profile.borrow().engine;
                    let Some(url) = crate::url_input::normalize_input(&u, engine) else {
                        return done.send(Reply::Err("URL vazia".into()));
                    };
                    if let Err(e) = agent_url_allowed(&url) {
                        return done.send(Reply::Err(e));
                    }
                    inner.sidebar.borrow_mut().set_url(id, &url);
                    view.load_uri(&url);
                }
                NavTarget::Back if view.can_go_back() => view.go_back(),
                NavTarget::Forward if view.can_go_forward() => view.go_forward(),
                NavTarget::Back | NavTarget::Forward => {
                    return done.send(Reply::Err("Não há página para onde ir no histórico desta aba".into()));
                }
                NavTarget::Reload => view.reload(),
            }
            wait_load(&inner, id, done);
        }
        Call::ReadPage { tab, interactive_only } => with_page(&inner, tab, done, move |_, view, done| {
            page_call(&view, &format!("__cesar.snapshot({interactive_only})"), move |r| {
                done.send(r.map_or_else(Reply::Err, |v| text_reply(v.as_str().unwrap_or_default())));
            });
        }),
        Call::GetText { tab } => with_page(&inner, tab, done, |_, view, done| {
            page_call(&view, "__cesar.text()", move |r| {
                done.send(r.map_or_else(Reply::Err, |v| text_reply(v.as_str().unwrap_or_default())));
            });
        }),
        Call::Screenshot { tab } => with_page(&inner, tab, done, |_, view, done| {
            // The virtual cursor stays out of the agent's picture.
            let v = view.clone();
            page_call(&view, "__cesar.cursorVisible(false)", move |_| screenshot(v, done));
        }),
        Call::Click { tab, r#ref } => with_page(&inner, tab, done, move |inner, view, done| {
            point_then(inner, view, Some(r#ref), done, move |inner, view, done| {
                act(inner, view, done, move |force: &str| {
                    format!("__cesar.click({ref}, {force})")
                });
            });
        }),
        Call::Type {
            tab,
            r#ref,
            text,
            submit,
        } => with_page(&inner, tab, done, move |inner, view, done| {
            let text = js_string(&text);
            point_then(inner, view, Some(r#ref), done, move |inner, view, done| {
                act(inner, view, done, move |force: &str| {
                    format!("__cesar.type({ref}, {text}, {submit}, {force})")
                });
            });
        }),
        Call::PressKey { tab, key } => with_page(&inner, tab, done, move |inner, view, done| {
            let key = js_string(&key);
            act(inner, view, done, move |force: &str| {
                format!("__cesar.key({key}, {force})")
            });
        }),
        Call::Scroll { tab, r#ref, dy } => with_page(&inner, tab, done, move |_, view, done| {
            let r = r#ref.map_or("null".to_string(), |n| n.to_string());
            page_call(&view, &format!("__cesar.scroll({r}, {dy})"), move |r| {
                done.send(r.map_or_else(Reply::Err, |v| text_reply(v.to_string())));
            });
        }),
        Call::RunJs { tab, code } => with_page(&inner, tab, done, move |_, view, done| {
            view.evaluate_javascript(&code, None, None, None::<&gtk::gio::Cancellable>, move |r| {
                done.send(match r {
                    Ok(v) if v.is_undefined() => text_reply("undefined"),
                    Ok(v) => text_reply(v.to_json(0).map_or_else(|| v.to_str().to_string(), |j| j.to_string())),
                    Err(e) => Reply::Err(format!("erro de JavaScript: {}", e.message())),
                });
            });
        }),
        Call::Console { tab, clear } => with_page(&inner, tab, done, move |_, view, done| {
            let script = if clear {
                "JSON.stringify((window.__cesarConsole || []).splice(0))"
            } else {
                "JSON.stringify(window.__cesarConsole || [])"
            };
            view.evaluate_javascript(script, None, None, None::<&gtk::gio::Cancellable>, move |r| {
                done.send(match r {
                    Ok(v) => text_reply(v.to_str().to_string()),
                    Err(e) => Reply::Err(e.message().to_string()),
                });
            });
        }),
        Call::Network { tab, clear } => match agent_tab(&inner, tab) {
            Ok(id) => {
                let mut log = inner.net_log.borrow_mut();
                let entries: Vec<serde_json::Value> = log
                    .get(&id)
                    .map_or_default(|q| q.iter().map(|(_, v)| v.clone()).collect());
                if clear {
                    log.remove(&id);
                }
                done.send(text_reply(serde_json::Value::Array(entries).to_string()));
            }
            Err(e) => done.send(Reply::Err(e)),
        },
    }
}

/// Makes `id` the active tab of the agent window (so the user sees what the agent
/// does) and returns its page, creating it if the tab was asleep.
fn agent_view(inner: &Shared, id: TabId) -> Option<webkit6::WebView> {
    if inner.sidebar_view.working() != Some(id) {
        inner.sidebar_view.set_working(Some(id));
        request_render(inner);
    }
    inner.agent_current.set(Some(id));
    if inner.agent_tabs.borrow_mut().insert(id) {
        update_agent_chrome(inner);
    }
    // Load the page without showing it: the user's visible tab is left alone.
    let url = inner.sidebar.borrow().tab(id)?.url.clone();
    let fresh = !inner.engine.borrow().has_view(id);
    let view = inner.engine.borrow_mut().show(id, &url);
    if fresh {
        connect_view(inner, id, &view);
        apply_site_zoom(inner, &view, &url);
    }
    let visible = inner.sidebar.borrow().active() == Some(id);
    let in_backstage = view.parent().as_ref() == Some(inner.backstage.upcast_ref::<gtk::Widget>());
    if !visible && !in_backstage {
        unparent_view(inner, &view);
        inner.backstage.add_overlay(&view);
    } else if visible && view.parent().is_none() {
        inner.stack.add_named(&view, Some(&format!("tab-{}", id.0)));
    }
    // Counts as used, so the sleep policy keeps the agent's tab awake.
    inner.last_used.borrow_mut().insert(id, std::time::Instant::now());
    Some(view)
}

/// Agent window: purple frame + strip only while the user looks at an agent tab (or
/// when the agent is waiting for an answer).
fn update_agent_chrome(inner: &Shared) {
    let Some(bar) = &inner.agent_bar else { return };
    let active = inner.sidebar.borrow().active();
    let on_agent_tab = active.is_some_and(|id| inner.agent_tabs.borrow().contains(&id));
    inner.frame.set_border(
        on_agent_tab
            .then(|| gtk::gdk::RGBA::parse(AGENT_PURPLE).ok().map(|c| (c, 2.0)))
            .flatten(),
    );
    bar.widget().set_reveal_child(on_agent_tab || bar.has_question());
}

fn page_summary(id: TabId, view: &webkit6::WebView) -> String {
    serde_json::json!({
        "tab": id.0,
        "url": view.uri().map_or_default(|u| u.to_string()),
        "title": view.title().map_or_default(|t| t.to_string()),
    })
    .to_string()
}

/// Replies once the page of `id` finishes loading, after `AGENT_LOAD_TIMEOUT_S`
/// (with a note), or with an error if the user presses Parar meanwhile.
fn wait_load(inner: &Shared, id: TabId, done: Done) {
    if stopped(inner) {
        return done.send(Reply::Err(STOPPED.into()));
    }
    let Some(view) = agent_view(inner, id) else {
        return done.send(Reply::Err("A aba não pôde ser carregada".into()));
    };
    if !view.is_loading() {
        return done.send(text_reply(page_summary(id, &view)));
    }
    let slot: Rc<RefCell<Option<Done>>> = Rc::new(RefCell::new(Some(done)));
    let handler: Rc<RefCell<Option<gtk::glib::SignalHandlerId>>> = Rc::new(RefCell::new(None));
    let finish = {
        let (slot, handler, view) = (slot.clone(), handler.clone(), view.downgrade());
        Rc::new(move |reply: Reply| {
            if let Some(done) = slot.take() {
                if let (Some(h), Some(v)) = (handler.take(), view.upgrade()) {
                    v.disconnect(h);
                }
                done.send(reply);
            }
        })
    };
    let f = finish.clone();
    let h = view.connect_load_changed(move |v, event| {
        if event == webkit6::LoadEvent::Finished {
            f(text_reply(page_summary(id, v)));
        }
    });
    handler.replace(Some(h));
    let (f, v) = (finish.clone(), view.downgrade());
    gtk::glib::timeout_add_seconds_local_once(AGENT_LOAD_TIMEOUT_S, move || {
        if let Some(v) = v.upgrade() {
            f(text_reply(format!(
                "{} (ainda carregando após {AGENT_LOAD_TIMEOUT_S} s)",
                page_summary(id, &v)
            )));
        } else {
            f(Reply::Err("A aba foi fechada".into()));
        }
    });
    if let Some(bar) = &inner.agent_bar {
        let f = finish.clone();
        bar.connect_stop(move || f(Reply::Err("O usuário parou o agente no Cesar".into())));
    }
}

const AGENT_WORLD: &str = "cesar-agent";
const AGENT_CONSOLE_JS: &str = include_str!("agent_console.js");
const AGENT_NET_LOG_MAX: usize = 300;
const AGENT_PAGE_JS: &str = include_str!("agent_page.js");
/// How long a Permitir/Negar question waits before counting as Negar.
const AGENT_CONFIRM_SECONDS: u32 = 120;
/// After a click or key, how long to wait for a navigation to start.
const AGENT_SETTLE_MS: u64 = 400;
/// After Permitir, form navigations from that tab pass the script-submit guard this long.
const AGENT_FORM_APPROVAL_S: u64 = 15;

fn confirm_seconds() -> u32 {
    // Tests shorten the wait; users always get the full two minutes.
    std::env::var("CESAR_AGENT_CONFIRM_SECONDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(AGENT_CONFIRM_SECONDS)
}

/// Resolves the tab, shows it, and runs `f` with its page.
fn with_page(inner: &Shared, tab: Option<u64>, done: Done, f: impl FnOnce(&Shared, webkit6::WebView, Done) + 'static) {
    match agent_tab(inner, tab) {
        Ok(id) => match agent_view(inner, id) {
            Some(view) => f(inner, view, done),
            None => done.send(Reply::Err("A aba não pôde ser carregada".into())),
        },
        Err(e) => done.send(Reply::Err(e)),
    }
}

/// Evaluates `expr` (after loading `agent_page.js`) in the agent's isolated world and
/// returns its JSON value; JS exceptions come back as `Err(message)`.
fn page_call(view: &webkit6::WebView, expr: &str, cb: impl FnOnce(Result<serde_json::Value, String>) + 'static) {
    let script = format!("{AGENT_PAGE_JS}\n;JSON.stringify({expr})");
    view.evaluate_javascript(
        &script,
        Some(AGENT_WORLD),
        None,
        None::<&gtk::gio::Cancellable>,
        move |r| {
            cb(match r {
                Ok(v) => {
                    let text = v.to_str();
                    serde_json::from_str(&text).map_err(|e| format!("resposta inválida da página: {e}"))
                }
                Err(e) => Err(e.message().to_string()),
            });
        },
    );
}

/// Runs an action that may submit a form: asks the user first when the page says so,
/// then repeats it with the approved host (the page re-checks it). Parar, a closed tab
/// or a changed form end the call with an error instead of acting.
fn act(inner: &Shared, view: webkit6::WebView, done: Done, expr: impl Fn(&str) -> String + 'static) {
    let weak = Rc::downgrade(inner);
    let first = expr("false");
    let v = view.clone();
    page_call(&view, &first, move |r| {
        let Some(inner) = weak.upgrade() else { return };
        let value = match r {
            Ok(v) => v,
            Err(e) => return done.send(Reply::Err(e)),
        };
        let Some(kind) = value.get("needsConfirm").and_then(|k| k.as_str()) else {
            return settle(&inner, v, done);
        };
        if stopped(&inner) {
            return done.send(Reply::Err(STOPPED.into()));
        }
        let host = value
            .get("host")
            .and_then(|h| h.as_str())
            .unwrap_or_default()
            .to_string();
        let question = if kind == "payment" {
            format!("Claude quer fazer um pagamento em {host}")
        } else {
            format!("Claude quer enviar um formulário em {host}")
        };
        let Some(bar) = inner.agent_bar.clone() else {
            return done.send(Reply::Err("sem faixa do agente".into()));
        };
        let weak = Rc::downgrade(&inner);
        let denied = format!("O usuário negou: {question}");
        let qid = bar.ask(&question, move |yes| {
            let Some(inner) = weak.upgrade() else { return };
            if stopped(&inner) {
                return done.send(Reply::Err(STOPPED.into()));
            }
            if !yes {
                return done.send(Reply::Err(denied));
            }
            // The tab may have been closed or put to sleep while the user decided.
            if !inner.engine.borrow().ids().into_iter().any(|id| owns(&inner, id, &v)) {
                return done.send(Reply::Err(
                    "A aba foi fechada antes da resposta; nada foi enviado".into(),
                ));
            }
            inner.agent_form_ok_until.set(Some(
                std::time::Instant::now() + std::time::Duration::from_secs(AGENT_FORM_APPROVAL_S),
            ));
            let weak = Rc::downgrade(&inner);
            let v2 = v.clone();
            let approved = js_string(&host);
            page_call(&v, &expr(&approved), move |r| match (r, weak.upgrade()) {
                (Ok(value), _) if value.get("needsConfirm").is_some() => done.send(Reply::Err(
                    "O formulário mudou depois da sua permissão; nada foi enviado".into(),
                )),
                (Ok(_), Some(inner)) => settle(&inner, v2, done),
                (Err(e), _) => done.send(Reply::Err(e)),
                (Ok(_), None) => {}
            });
        });
        gtk::glib::timeout_add_seconds_local_once(confirm_seconds(), move || bar.cancel_question(qid));
    });
}

/// After an action: if it started a navigation, wait for the page; else reply now.
fn settle(inner: &Shared, view: webkit6::WebView, done: Done) {
    let weak = Rc::downgrade(inner);
    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(AGENT_SETTLE_MS), move || {
        let Some(inner) = weak.upgrade() else { return };
        if stopped(&inner) {
            return done.send(Reply::Err(STOPPED.into()));
        }
        if let Some(host) = inner.agent_blocked_submit.take() {
            return done.send(Reply::Err(format!(
                "A página tentou enviar um formulário para {host} por script; o envio foi bloqueado. \
                 Use o botão de enviar (click) ou type com submit:true para pedir permissão."
            )));
        }
        let id = inner
            .engine
            .borrow()
            .ids()
            .into_iter()
            .find(|id| owns(&inner, *id, &view));
        match id {
            Some(id) if view.is_loading() => wait_load(&inner, id, done),
            Some(id) => done.send(text_reply(format!("ok · {}", page_summary(id, &view)))),
            None => done.send(text_reply("ok")),
        }
    });
}

/// Agent window downloads ask first: the download is cancelled, and started again
/// (marked as allowed) only if the user says Permitir.
fn guard_agent_downloads(inner: &Shared) {
    let Some(bar) = inner.agent_bar.clone() else { return };
    let allowed: Rc<RefCell<std::collections::HashSet<String>>> = Rc::default();
    let session = inner.engine.borrow().factory().session().clone();
    let weak_session = session.downgrade();
    session.connect_download_started(move |_, download| {
        let Some(uri) = download.request().and_then(|r| r.uri()).map(|u| u.to_string()) else {
            return;
        };
        if allowed.borrow_mut().remove(&uri) {
            return;
        }
        download.cancel();
        let file = uri
            .split(['?', '#'])
            .next()
            .and_then(|u| u.rsplit('/').next())
            .filter(|f| !f.is_empty())
            .unwrap_or("um arquivo")
            .to_string();
        let (allowed, weak_session, uri2) = (allowed.clone(), weak_session.clone(), uri.clone());
        let qid = bar.ask(&format!("Claude quer baixar {file}"), move |yes| {
            if yes && let Some(s) = weak_session.upgrade() {
                allowed.borrow_mut().insert(uri2.clone());
                s.download_uri(&uri2);
            }
        });
        let bar = bar.clone();
        gtk::glib::timeout_add_seconds_local_once(confirm_seconds(), move || bar.cancel_question(qid));
    });
}

/// Records the tab's requests for the `network` tool (method, URL, then status/type).
fn log_requests(inner: &Shared, id: TabId, view: &webkit6::WebView) {
    let weak = Rc::downgrade(inner);
    let seq = Rc::new(Cell::new(0u64));
    view.connect_resource_load_started(move |_, resource, request| {
        let Some(inner) = weak.upgrade() else { return };
        let n = seq.get() + 1;
        seq.set(n);
        let entry = serde_json::json!({
            "method": request.http_method().map_or_else(|| "GET".into(), |m| m.to_string()),
            "url": request.uri().map_or_default(|u| u.to_string()),
            "status": null,
            "type": null,
        });
        {
            let mut log = inner.net_log.borrow_mut();
            let q = log.entry(id).or_default();
            q.push_back((n, entry));
            while q.len() > AGENT_NET_LOG_MAX {
                q.pop_front();
            }
        }
        let weak = Rc::downgrade(&inner);
        let fill = move |resource: &webkit6::WebResource, failed: Option<String>| {
            let Some(inner) = weak.upgrade() else { return };
            let mut log = inner.net_log.borrow_mut();
            let Some(q) = log.get_mut(&id) else { return };
            if let Some((_, e)) = q.iter_mut().rev().find(|(k, _)| *k == n) {
                if let Some(r) = resource.response() {
                    e["status"] = r.status_code().into();
                    e["type"] = r.mime_type().map(|m| m.to_string()).into();
                }
                if let Some(err) = failed {
                    e["error"] = err.into();
                }
            }
        };
        let f = fill.clone();
        resource.connect_finished(move |r| f(r, None));
        resource.connect_failed(move |r, err| fill(r, Some(err.message().to_string())));
    });
}

/// Glides the virtual cursor to `r#ref` (when given), waits for it to arrive, then runs
/// `then` — so the user sees where the agent acts before it happens.
fn point_then(
    inner: &Shared,
    view: webkit6::WebView,
    r#ref: Option<u32>,
    done: Done,
    then: impl FnOnce(&Shared, webkit6::WebView, Done) + 'static,
) {
    let Some(r) = r#ref else { return then(inner, view, done) };
    let weak = Rc::downgrade(inner);
    let v = view.clone();
    page_call(&view, &format!("__cesar.point({r})"), move |res| {
        let wait = match res {
            Ok(value) => value.get("waitMs").and_then(serde_json::Value::as_u64).unwrap_or(0),
            Err(e) => return done.send(Reply::Err(e)),
        };
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(wait + 40), move || {
            let Some(inner) = weak.upgrade() else { return };
            if stopped(&inner) {
                return done.send(Reply::Err(STOPPED.into()));
            }
            then(&inner, v, done);
        });
    });
}

/// PNG of the visible page, then the virtual cursor is shown again.
fn screenshot(view: webkit6::WebView, done: Done) {
    let v = view.clone();
    view.snapshot(
        webkit6::SnapshotRegion::Visible,
        webkit6::SnapshotOptions::NONE,
        None::<&gtk::gio::Cancellable>,
        move |r| {
            page_call(&v, "__cesar.cursorVisible(true)", |_| {});
            done.send(match r {
                Ok(texture) => Reply::Ok(vec![Content::Image {
                    png_base64: crate::agent::base64::encode(&texture.save_to_png_bytes()),
                }]),
                Err(e) => Reply::Err(format!("screenshot falhou: {e}")),
            });
        },
    );
}

/// How long the sidebar keeps showing the agent's working tab after a call ends.
const AGENT_WORKING_LINGER_MS: u64 = 6000;

/// Wraps `done` so the "working" mark on the sidebar fades out a moment after the last
/// call ends (a newer call keeps it).
fn working_until_done(inner: &Shared, done: Done) -> Done {
    let call = inner.agent_calls.get() + 1;
    inner.agent_calls.set(call);
    inner.agent_in_flight.set(inner.agent_in_flight.get() + 1);
    let weak = Rc::downgrade(inner);
    Done::new(move |reply| {
        if let Some(inner) = weak.upgrade() {
            inner.agent_in_flight.set(inner.agent_in_flight.get().saturating_sub(1));
        }
        done.send(reply);
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(AGENT_WORKING_LINGER_MS), move || {
            if let Some(inner) = weak.upgrade()
                && inner.agent_calls.get() == call
                && inner.sidebar_view.working().is_some()
            {
                inner.sidebar_view.set_working(None);
                request_render(&inner);
            }
        });
    })
}

/// Agent tools refuse local files (`file:`): an MCP host without file access must not
/// gain it through the browser. Tests opt in with `CESAR_AGENT_ALLOW_FILE=1`.
fn agent_url_allowed(url: &str) -> Result<(), String> {
    if url.starts_with("file:") && std::env::var("CESAR_AGENT_ALLOW_FILE").as_deref() != Ok("1") {
        return Err("O agente não abre arquivos locais (file:)".into());
    }
    Ok(())
}

const AGENT_NOTIFICATION_ID: &str = "agent-question";

/// A question from the agent must reach the user wherever they are: the strip shows
/// even off the agent's tabs, and a desktop notification opens the agent window.
fn watch_agent_questions(app: &adw::Application, inner: &Shared) {
    if app.lookup_action("show-agent").is_none() {
        let action = gtk::gio::SimpleAction::new("show-agent", None);
        action.connect_activate(|_, _| {
            if let Some(inner) = AGENT_WINDOW.with(|w| w.borrow().upgrade()) {
                if let Some(id) = inner.agent_current.get() {
                    inner.sidebar.borrow_mut().activate(id);
                    refresh(&inner);
                }
                inner.window.present();
            }
        });
        app.add_action(&action);
    }
    let Some(bar) = inner.agent_bar.clone() else { return };
    let weak = Rc::downgrade(inner);
    let app = app.downgrade();
    bar.connect_question_changed(move || {
        let (Some(inner), Some(app)) = (weak.upgrade(), app.upgrade()) else {
            return;
        };
        update_agent_chrome(&inner);
        match inner.agent_bar.as_ref().and_then(AgentBar::question_text) {
            Some(text) => {
                let n = gtk::gio::Notification::new("Claude precisa da sua permissão");
                n.set_body(Some(&text));
                n.set_priority(gtk::gio::NotificationPriority::High);
                n.set_default_action("app.show-agent");
                n.add_button("Ver no Cesar", "app.show-agent");
                app.send_notification(Some(AGENT_NOTIFICATION_ID), &n);
            }
            None => app.withdraw_notification(AGENT_NOTIFICATION_ID),
        }
    });
}
