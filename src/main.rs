use adw::prelude::*;

/// Records `perf::mark_first_frame` after the window's first paint, then lets go.
fn watch_first_frame(window: &adw::ApplicationWindow) {
    window.connect_realize(|w| {
        let Some(clock) = w.frame_clock() else { return };
        let handler = std::rc::Rc::new(std::cell::RefCell::new(None));
        let h = handler.clone();
        let id = clock.connect_after_paint(move |clock| {
            cesar::perf::mark_first_frame();
            if let Some(id) = h.borrow_mut().take() {
                clock.disconnect(id);
            }
        });
        handler.replace(Some(id));
    });
}

fn main() -> gtk::glib::ExitCode {
    cesar::perf::mark_start();
    let app_id = cesar::instance::app_id(cesar::instance::name().as_deref());
    let app = adw::Application::builder().application_id(app_id).build();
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
        let window = cesar::ui::window::build_window(app, cesar::ui::window::WindowKind::Normal);
        watch_first_frame(&window);
        window.present();
    });
    app.run()
}
