//! The app side of the agent socket: accepts `cesar-mcp` connections on the GTK main
//! loop, checks the token, parses the call and hands it to the agent window.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use gtk::gio;
use gtk::glib;

use crate::agent::auth::{AgentPaths, agent_paths, new_token, token_matches, write_token};
use crate::agent::protocol::{Reply, ReplyLine, Request, encode_line};
use crate::agent::tools::parse_call;

fn paths() -> AgentPaths {
    agent_paths(&crate::agent::auth::runtime_dir())
}

/// Starts listening; the socket and token are removed when the app shuts down.
pub fn start(app: &adw::Application) {
    let p = paths();
    let token = new_token();
    if let Err(e) = write_token(&p, &token) {
        glib::g_warning!("cesar", "agent socket disabled: cannot write token: {e}");
        return;
    }
    let _ = std::fs::remove_file(&p.socket);
    let service = gio::SocketService::new();
    let address = gio::UnixSocketAddress::new(&p.socket);
    if let Err(e) = service.add_address(
        &address,
        gio::SocketType::Stream,
        gio::SocketProtocol::Default,
        None::<&glib::Object>,
    ) {
        glib::g_warning!("cesar", "agent socket disabled: {e}");
        return;
    }
    let token = Rc::new(token);
    let app_weak = app.downgrade();
    service.connect_incoming(move |_, connection, _| {
        if let Some(app) = app_weak.upgrade() {
            serve(&app, connection.clone(), token.clone());
        }
        false
    });
    service.start();
    // Keep the service alive with the app; clean up files on shutdown.
    let keep = RefCell::new(Some(service));
    let files: (PathBuf, PathBuf) = (p.socket.clone(), p.token.clone());
    app.connect_shutdown(move |_| {
        if let Some(s) = keep.take() {
            s.stop();
        }
        let _ = std::fs::remove_file(&files.0);
        let _ = std::fs::remove_file(&files.1);
    });
}

/// Writes asynchronously: a peer that stops reading must never freeze the browser.
fn write_reply(connection: &gio::SocketConnection, id: u64, reply: Reply) {
    let line = encode_line(&ReplyLine { id, reply }).into_bytes();
    let conn = connection.clone();
    connection
        .output_stream()
        .write_all_async(line, glib::Priority::DEFAULT, gio::Cancellable::NONE, move |r| {
            if let Err((_, e)) = r {
                glib::g_warning!("cesar", "agent reply not sent: {e}");
                let _ = conn.close(gio::Cancellable::NONE);
            }
        });
}

/// Reads requests line by line on one connection until it closes.
fn serve(app: &adw::Application, connection: gio::SocketConnection, token: Rc<String>) {
    let input = gio::DataInputStream::new(&connection.input_stream());
    read_next(app.downgrade(), connection, input, token);
}

fn read_next(
    app: glib::WeakRef<adw::Application>,
    connection: gio::SocketConnection,
    input: gio::DataInputStream,
    token: Rc<String>,
) {
    let input2 = input.clone();
    input.read_line_utf8_async(glib::Priority::DEFAULT, gio::Cancellable::NONE, move |result| {
        let line = match result {
            Ok(Some(line)) => line,
            _ => {
                let _ = connection.close(gio::Cancellable::NONE);
                return;
            }
        };
        let Some(app_strong) = app.upgrade() else { return };
        let request: Request = match serde_json::from_str(line.trim()) {
            Ok(r) => r,
            Err(e) => {
                // The connection closes once the async reply is written and dropped.
                write_reply(&connection, 0, Reply::Err(format!("bad request: {e}")));
                return;
            }
        };
        if !token_matches(&token, &request.token) {
            write_reply(&connection, request.id, Reply::Err("unauthorized".into()));
            return;
        }
        let id = request.id;
        match parse_call(&request.tool, &request.args) {
            Err(e) => write_reply(&connection, id, Reply::Err(e)),
            Ok(call) => {
                let conn = connection.clone();
                super::window::agent_dispatch(&app_strong, call, Box::new(move |reply| write_reply(&conn, id, reply)));
            }
        }
        read_next(app, connection, input2, token);
    });
}
