use adw::prelude::*;

const APP_ID: &str = "app.cesar.Cesar";

fn main() -> gtk::glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(|app| {
        cesar::ui::window::build_window(app).present();
    });
    app.run()
}
