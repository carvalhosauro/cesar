use adw::prelude::*;

const APP_ID: &str = "app.cesar.Cesar";

fn main() -> gtk::glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| {
        // A second launch reaches the running app: show the existing window instead of
        // opening another one over the same profile.
        if let Some(window) = app.active_window() {
            window.present();
            return;
        }
        cesar::ui::window::build_window(app).present();
    });
    app.run()
}
