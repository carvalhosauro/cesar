//! Page-side agent actions: running the agent's script world, acting with confirmation,
//! settling, the virtual cursor, screenshots, request and download guards.

use super::*;

pub(in crate::ui::window) const AGENT_WORLD: &str = "cesar-agent";
pub(in crate::ui::window) const AGENT_CONSOLE_JS: &str = include_str!("../../agent_console.js");
pub(in crate::ui::window) const AGENT_NET_LOG_MAX: usize = 300;
pub(in crate::ui::window) const AGENT_PAGE_JS: &str = include_str!("../../agent_page.js");
/// How long a Permitir/Negar question waits before counting as Negar.
pub(in crate::ui::window) const AGENT_CONFIRM_SECONDS: u32 = 120;
/// After a click or key, how long to wait for a navigation to start.
pub(in crate::ui::window) const AGENT_SETTLE_MS: u64 = 400;
/// After Permitir, form navigations from that tab pass the script-submit guard this long.
pub(in crate::ui::window) const AGENT_FORM_APPROVAL_S: u64 = 15;

pub(in crate::ui::window) fn confirm_seconds() -> u32 {
    // Tests shorten the wait; users always get the full two minutes.
    std::env::var("CESAR_AGENT_CONFIRM_SECONDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(AGENT_CONFIRM_SECONDS)
}

/// Resolves the tab, shows it, and runs `f` with its page.
pub(in crate::ui::window) fn with_page(
    inner: &Shared,
    tab: Option<u64>,
    done: Done,
    f: impl FnOnce(&Shared, webkit6::WebView, Done) + 'static,
) {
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
pub(in crate::ui::window) fn page_call(
    view: &webkit6::WebView,
    expr: &str,
    cb: impl FnOnce(Result<serde_json::Value, String>) + 'static,
) {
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
pub(in crate::ui::window) fn act(
    inner: &Shared,
    view: webkit6::WebView,
    done: Done,
    expr: impl Fn(&str) -> String + 'static,
) {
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
pub(in crate::ui::window) fn settle(inner: &Shared, view: webkit6::WebView, done: Done) {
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
pub(in crate::ui::window) fn guard_agent_downloads(inner: &Shared) {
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
pub(in crate::ui::window) fn log_requests(inner: &Shared, id: TabId, view: &webkit6::WebView) {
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
pub(in crate::ui::window) fn point_then(
    inner: &Shared,
    view: webkit6::WebView,
    r#ref: Option<u32>,
    done: Done,
    then: impl FnOnce(&Shared, webkit6::WebView, Done) + 'static,
) {
    let Some(r) = r#ref else { return then(inner, view, done) };
    let weak = Rc::downgrade(inner);
    let v = view.clone();
    // While recording, the cursor keeps the recording's look even on a freshly loaded page.
    let expr = match record::cursor_style_js(inner, &view) {
        Some(style) => format!("({style}, __cesar.point({r}))"),
        None => format!("__cesar.point({r})"),
    };
    page_call(&view, &expr, move |res| {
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
pub(in crate::ui::window) fn screenshot(view: webkit6::WebView, done: Done) {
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
pub(in crate::ui::window) const AGENT_WORKING_LINGER_MS: u64 = 6000;

/// Wraps `done` so the "working" mark on the sidebar fades out a moment after the last
/// call ends (a newer call keeps it).
pub(in crate::ui::window) fn working_until_done(inner: &Shared, done: Done) -> Done {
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
pub(in crate::ui::window) fn agent_url_allowed(url: &str) -> Result<(), String> {
    if url.starts_with("file:") && std::env::var("CESAR_AGENT_ALLOW_FILE").as_deref() != Ok("1") {
        return Err("O agente não abre arquivos locais (file:)".into());
    }
    Ok(())
}

/// Agent window, a call in flight: a form submitted by page script (not through the
/// approved path) is blocked — the agent can't bypass the question. True when blocked.
pub(in crate::ui::window) fn block_script_submit(
    inner: &Shared,
    decision: &webkit6::PolicyDecision,
    action: &webkit6::NavigationAction,
) -> bool {
    let blocked = inner.kind == WindowKind::Agent
        && inner.agent_in_flight.get() > 0
        && matches!(
            action.navigation_type(),
            webkit6::NavigationType::FormSubmitted | webkit6::NavigationType::FormResubmitted
        )
        && !inner
            .agent_form_ok_until
            .get()
            .is_some_and(|t| std::time::Instant::now() < t);
    if blocked {
        let host = action
            .request()
            .and_then(|r| r.uri())
            .and_then(|u| url::Url::parse(&u).ok())
            .and_then(|u| u.host_str().map(str::to_string))
            .unwrap_or_default();
        inner.agent_blocked_submit.replace(Some(host));
        decision.ignore();
    }
    blocked
}

pub(in crate::ui::window) const AGENT_NOTIFICATION_ID: &str = "agent-question";

/// A question from the agent must reach the user wherever they are: the strip shows
/// even off the agent's tabs, and a desktop notification opens the agent window.
pub(in crate::ui::window) fn watch_agent_questions(app: &adw::Application, inner: &Shared) {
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
