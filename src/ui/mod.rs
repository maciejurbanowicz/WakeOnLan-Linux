//! GTK 4 / libadwaita front-end. Everything here runs on the main thread.

mod editor;
mod row;
mod window;

use adw::prelude::*;
use gtk::{gdk, glib};

pub const APP_ID: &str = "space.murb.WakeOnLAN";

const CSS: &str = "
.status-dot { min-width: 14px; min-height: 14px; border-radius: 7px; background: #9a9996; }
.status-dot.online { background: #33d17a; }
.status-dot.offline { background: #e01b24; }
";

pub fn run() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|_| {
        gtk::Window::set_default_icon_name(APP_ID);
        let provider = gtk::CssProvider::new();
        provider.load_from_string(CSS);
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });
    // One window only: launching the app again just raises it. Two windows
    // would each poll, and overwrite each other's saved list.
    app.connect_activate(|app| match app.active_window() {
        Some(window) => window.present(),
        None => window::open(app),
    });
    app.run()
}
