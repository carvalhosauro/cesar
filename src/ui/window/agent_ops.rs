//! Agent (MCP) side of the window: tool dispatch, page actions, confirmations and the
//! agent window chrome. A child of `window` so it shares `Inner` without widening it.

use super::*;
use crate::agent::protocol::{Content, Reply};
use crate::agent::tools::{Call, NavTarget};

mod frames;
mod page;
pub(super) mod record;
pub(super) use page::*;
thread_local! {
    /// The open agent window, if any.
    pub(super) static AGENT_WINDOW: RefCell<std::rc::Weak<Inner>> = const { RefCell::new(std::rc::Weak::new()) };
}

/// Exactly one reply per tool call: `send` consumes it, and dropping it unsent (the
/// agent window closed mid-call, a page went away) still answers with an error, so the
/// bridge never waits for nothing.
pub(super) struct Done(Option<Box<dyn FnOnce(Reply)>>);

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

pub(super) const STOPPED: &str = "O usuário parou o agente no Cesar";

pub(super) fn stopped(inner: &Shared) -> bool {
    inner.agent_bar.as_ref().is_some_and(AgentBar::is_stopped)
}

pub(super) fn text_reply(t: impl Into<String>) -> Reply {
    Reply::Ok(vec![Content::text(t)])
}

/// `s` as a JavaScript string literal (JSON-quoted).
#[expect(clippy::expect_used, reason = "serializing a str to JSON cannot fail")]
pub(super) fn js_string(s: &str) -> String {
    serde_json::to_string(s).expect("str serializes")
}

/// The agent window, opened (without stealing focus from a user window) if needed.
#[expect(
    clippy::expect_used,
    reason = "build() registers the agent window in AGENT_WINDOW before returning"
)]
pub(super) fn agent_window(app: &adw::Application) -> Shared {
    if let Some(inner) = AGENT_WINDOW.with(|w| w.borrow().upgrade()) {
        return inner;
    }
    let window = build(app, WindowKind::Agent, None);
    if std::env::var("CESAR_AGENT_VISIBLE").is_ok_and(|v| v == "1") {
        // Benchmarks of visible pages (video): the compositor won't un-minimize on request.
        window.present();
    } else {
        // Never steal focus from what the user is doing: it waits in the taskbar.
        window.minimize();
        window.set_visible(true); // not present(): that would ask the compositor for focus
    }
    AGENT_WINDOW
        .with(|w| w.borrow().upgrade())
        .expect("agent window registered itself")
}

/// Resolves `tab` (None = active tab) to a tab of the agent window.
pub(super) fn agent_tab(inner: &Shared, tab: Option<u64>) -> Result<TabId, String> {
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

/// `perf_stats`: turns the counters on and reads them, with the app's PID.
fn perf_reply(reset: bool) -> Reply {
    crate::perf::set_enabled(true);
    let mut v = crate::perf::snapshot(reset);
    v["pid"] = std::process::id().into();
    text_reply(v.to_string())
}

/// `perf_stats` with `frames`/`picture`: the counters plus offscreen renders of the page frame.
fn perf_frames_reply(inner: &Shared, reset: bool, frames: u32, picture: bool) -> Reply {
    let Reply::Ok(mut content) = perf_reply(reset) else {
        return Reply::Err("contadores indisponíveis".into());
    };
    match frames::render_frames(inner, frames, picture) {
        Ok((json, png)) => {
            content.push(Content::text(json.to_string()));
            if let Some(png) = png {
                content.push(Content::Image {
                    png_base64: crate::agent::base64::encode(&png),
                });
            }
            Reply::Ok(content)
        }
        Err(e) => Reply::Err(e),
    }
}

/// Runs one tool call from the agent socket; `done` gets exactly one reply.
pub(crate) fn agent_dispatch(app: &adw::Application, call: Call, reply: Box<dyn FnOnce(Reply)>) {
    // Measuring must not change what is measured: no agent window for perf_stats.
    if let Call::PerfStats {
        reset,
        frames: 0,
        picture: false,
    } = call
    {
        return reply(perf_reply(reset));
    }
    let inner = agent_window(app);
    let done = working_until_done(&inner, Done(Some(reply)));
    if stopped(&inner) {
        done.send(Reply::Err(STOPPED.into()));
        return;
    }
    match call {
        Call::PerfAnimate { .. } => done.send(match frames::animate_fold(&inner) {
            Ok(json) => text_reply(json.to_string()),
            Err(e) => Reply::Err(e),
        }),
        Call::PerfStats { reset, frames, picture } => done.send(perf_frames_reply(&inner, reset, frames, picture)),
        Call::TabsList | Call::TabOpen { .. } | Call::TabClose { .. } | Call::Navigate { .. } => {
            tab_dispatch(&inner, call, done);
        }
        Call::Click { .. } | Call::Type { .. } | Call::PressKey { .. } | Call::Scroll { .. } => {
            act_dispatch(&inner, call, done);
        }
        _ => read_dispatch(&inner, call, done),
    }
}

/// Tabs and navigation.
fn tab_dispatch(inner: &Shared, call: Call, done: Done) {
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
            refresh(inner);
            wait_load(inner, id, done);
        }
        Call::TabClose { tab } => match agent_tab(inner, Some(tab)) {
            Ok(id) => {
                handle(inner, SidebarAction::Close(id));
                if inner.sidebar.borrow().tab(id).is_some() {
                    done.send(Reply::Err(format!("A aba {tab} não pôde ser fechada")));
                } else {
                    done.send(text_reply(format!("Aba {tab} fechada")));
                }
            }
            Err(e) => done.send(Reply::Err(e)),
        },
        Call::Navigate { tab, to } => {
            let view = match agent_tab(inner, tab).map(|id| (id, agent_view(inner, id))) {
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
            wait_load(inner, id, done);
        }
        other => done.send(Reply::Err(format!("chamada fora de lugar: {other:?}"))),
    }
}

/// Reading a page: outline, text, screenshot, JS, console, network.
fn read_dispatch(inner: &Shared, call: Call, done: Done) {
    match call {
        Call::ReadPage { tab, interactive_only } => with_page(inner, tab, done, move |_, view, done| {
            page_call(&view, &format!("__cesar.snapshot({interactive_only})"), move |r| {
                done.send(r.map_or_else(Reply::Err, |v| text_reply(v.as_str().unwrap_or_default())));
            });
        }),
        Call::GetText { tab } => with_page(inner, tab, done, |_, view, done| {
            page_call(&view, "__cesar.text()", move |r| {
                done.send(r.map_or_else(Reply::Err, |v| text_reply(v.as_str().unwrap_or_default())));
            });
        }),
        Call::Screenshot { tab } => with_page(inner, tab, done, |inner, view, done| {
            // The virtual cursor stays out of the agent's picture, except while recording
            // (hiding it would make it blink in the video).
            if record::is_recording(inner) {
                return screenshot(view, done);
            }
            let v = view.clone();
            page_call(&view, "__cesar.cursorVisible(false)", move |_| screenshot(v, done));
        }),
        Call::RecordStart { tab, badge } => record::start(inner, tab, badge, done),
        Call::RecordStop => record::stop(inner, done),
        Call::RunJs { tab, code } => with_page(inner, tab, done, move |_, view, done| {
            view.evaluate_javascript(&code, None, None, None::<&gtk::gio::Cancellable>, move |r| {
                done.send(match r {
                    Ok(v) if v.is_undefined() => text_reply("undefined"),
                    Ok(v) => text_reply(v.to_json(0).map_or_else(|| v.to_str().to_string(), |j| j.to_string())),
                    Err(e) => Reply::Err(format!("erro de JavaScript: {}", e.message())),
                });
            });
        }),
        Call::Console { tab, clear } => with_page(inner, tab, done, move |_, view, done| {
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
        Call::Network { tab, clear } => match agent_tab(inner, tab) {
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
        other => done.send(Reply::Err(format!("chamada fora de lugar: {other:?}"))),
    }
}

/// Acting on a page: click, type, keys, scroll.
fn act_dispatch(inner: &Shared, call: Call, done: Done) {
    match call {
        Call::Click { tab, r#ref } => with_page(inner, tab, done, move |inner, view, done| {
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
        } => with_page(inner, tab, done, move |inner, view, done| {
            let text = js_string(&text);
            point_then(inner, view, Some(r#ref), done, move |inner, view, done| {
                act(inner, view, done, move |force: &str| {
                    format!("__cesar.type({ref}, {text}, {submit}, {force})")
                });
            });
        }),
        Call::PressKey { tab, key } => with_page(inner, tab, done, move |inner, view, done| {
            let key = js_string(&key);
            act(inner, view, done, move |force: &str| {
                format!("__cesar.key({key}, {force})")
            });
        }),
        Call::Scroll { tab, r#ref, dy } => with_page(inner, tab, done, move |_, view, done| {
            let r = r#ref.map_or("null".to_string(), |n| n.to_string());
            page_call(&view, &format!("__cesar.scroll({r}, {dy})"), move |r| {
                done.send(r.map_or_else(Reply::Err, |v| text_reply(v.to_string())));
            });
        }),
        other => done.send(Reply::Err(format!("chamada fora de lugar: {other:?}"))),
    }
}

/// Makes `id` the active tab of the agent window (so the user sees what the agent
/// does) and returns its page, creating it if the tab was asleep.
pub(super) fn agent_view(inner: &Shared, id: TabId) -> Option<webkit6::WebView> {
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
pub(super) fn update_agent_chrome(inner: &Shared) {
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

pub(super) fn page_summary(id: TabId, view: &webkit6::WebView) -> String {
    serde_json::json!({
        "tab": id.0,
        "url": view.uri().map_or_default(|u| u.to_string()),
        "title": view.title().map_or_default(|t| t.to_string()),
    })
    .to_string()
}

/// Replies once the page of `id` finishes loading, after `AGENT_LOAD_TIMEOUT_S`
/// (with a note), or with an error if the user presses Parar meanwhile.
pub(super) fn wait_load(inner: &Shared, id: TabId, done: Done) {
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
