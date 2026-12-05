use adw::prelude::*;

const APP_ID: &str = "app.cesar.Cesar";

fn main() -> gtk::glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    // Agents (cesar-mcp) reach the running app through this socket.
    app.connect_startup(cesar::ui::agent_server::start);
    app.connect_activate(|app| {
        // A second launch reaches the running app: show the existing window instead of
        // opening another one over the same profile.
        let normal = app.windows().into_iter().find(|w| {
            !w.has_css_class(cesar::ui::window::INCOGNITO_CLASS) && !w.has_css_class(cesar::ui::window::AGENT_CLASS)
        });
        if let Some(window) = normal {
            window.present();
            return;
        }
        cesar::ui::window::build_window(app, cesar::ui::window::WindowKind::Normal).present();
    });
    app.run()
}
