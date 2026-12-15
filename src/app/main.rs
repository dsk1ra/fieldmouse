//! The window.

mod app;
mod drawing;
mod pages;
mod shortcut;
mod worker;

use adw::prelude::*;
use fieldmouse::{APP_ID, simulator};
use gtk::{gio, glib};

const STYLE: &str = "
.navigation-sidebar.places { background: none; }
.status { font-feature-settings: 'tnum'; }
.keys { min-height: 72px; border-radius: 12px; border: 2px dashed alpha(currentColor, 0.25); }
.keys:focus { border: 2px solid var(--accent-bg-color); outline: none; }
togglegroup.wide { margin: 2px 0; }
";

fn main() -> glib::ExitCode {
    let mut flags = gio::ApplicationFlags::default();
    if std::env::args().any(|arg| arg == "--simulate") {
        simulator::simulate();
        flags |= gio::ApplicationFlags::NON_UNIQUE; // next to a window for the real mouse
    }
    let application = adw::Application::builder().application_id(APP_ID).flags(flags).build();
    application.connect_startup(|application| {
        let style = gtk::CssProvider::new();
        style.load_from_string(STYLE);
        let display = gtk::gdk::Display::default().expect("a display");
        gtk::style_context_add_provider_for_display(
            &display,
            &style,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        application.set_accels_for_action("window.close", &["<Control>w", "<Control>q"]);
    });
    application.connect_activate(|application| match application.active_window() {
        Some(window) => window.present(),
        None => app::open(application),
    });
    application.run_with_args::<&str>(&[])
}
