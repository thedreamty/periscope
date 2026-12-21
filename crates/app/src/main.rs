mod config;
mod deps;
mod i18n;
mod keymap;
mod media;
mod qr;
mod session;
mod updater;
mod window;

use gstreamer as gst;
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use tracing_subscriber::EnvFilter;

use crate::window::PeriscopeWindow;

const APP_ID: &str = "io.github.thedreamty.Periscope";
const GRESOURCE_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/periscope.gresource"));

fn main() -> glib::ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    gst::init().expect("failed to initialize GStreamer");

    let resource = gio::Resource::from_data(&glib::Bytes::from_static(GRESOURCE_BYTES))
        .expect("failed to load embedded GResource");
    gio::resources_register(&resource);

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("failed to start Tokio runtime");
    let rt_handle = runtime.handle().clone();

    let app = adw::Application::builder().application_id(APP_ID).build();

    app.connect_startup(|_| {
        if let Some(display) = gdk::Display::default() {
            let icon_theme = gtk4::IconTheme::for_display(&display);
            icon_theme.add_resource_path("/io/github/thedreamty/Periscope/icons");

            let css = gtk4::CssProvider::new();
            css.load_from_resource("/io/github/thedreamty/Periscope/style.css");
            gtk4::style_context_add_provider_for_display(
                &display,
                &css,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });

    app.connect_activate(move |app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        let win = PeriscopeWindow::new(app, rt_handle.clone());
        win.present();
    });

    app.run()
}
