mod config;
mod deps;
mod i18n;
mod keymap;
mod media;
mod qr;
mod session;
mod tray;
mod updater;
mod window;

use std::cell::RefCell;
use std::rc::Rc;

use gstreamer as gst;
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use tracing_subscriber::EnvFilter;

use crate::window::{ConnectRequest, PeriscopeWindow};

const APP_ID: &str = "io.github.thedreamty.Periscope";
const GRESOURCE_BYTES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/periscope.gresource"));

fn parse_connect_request(args: &[String]) -> Option<ConnectRequest> {
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        if arg == "--connect-last" {
            return Some(ConnectRequest::Last);
        }
        if arg == "--connect" {
            if let Some(serial) = iter.next() {
                if !serial.trim().is_empty() {
                    return Some(ConnectRequest::Serial(serial.trim().to_string()));
                }
            }
        }
        if let Some(serial) = arg.strip_prefix("--connect=") {
            if !serial.trim().is_empty() {
                return Some(ConnectRequest::Serial(serial.trim().to_string()));
            }
        }
    }
    None
}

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

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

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

    let win_slot: Rc<RefCell<Option<PeriscopeWindow>>> = Rc::new(RefCell::new(None));

    {
        let win_slot = win_slot.clone();
        let rt_handle = rt_handle.clone();
        app.connect_activate(move |app| {
            let mut slot = win_slot.borrow_mut();
            let win = slot.get_or_insert_with(|| PeriscopeWindow::new(app, rt_handle.clone()));
            win.present();
        });
    }

    {
        let win_slot = win_slot.clone();
        let rt_handle = rt_handle.clone();
        app.connect_command_line(move |app, cmdline| {
            let args: Vec<String> = cmdline
                .arguments()
                .into_iter()
                .map(|s| s.to_string_lossy().to_string())
                .collect();
            let req = parse_connect_request(&args);

            let mut slot = win_slot.borrow_mut();
            let win = slot.get_or_insert_with(|| PeriscopeWindow::new(app, rt_handle.clone()));
            win.present();
            if let Some(request) = req {
                win.connect_request(request);
            }
            0.into()
        });
    }

    app.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cli_connect_flags() {
        assert_eq!(parse_connect_request(&["periscope".into()]), None);
        assert_eq!(
            parse_connect_request(&["periscope".into(), "--connect-last".into()]),
            Some(ConnectRequest::Last)
        );
        assert_eq!(
            parse_connect_request(&["periscope".into(), "--connect".into(), "ABC123".into()]),
            Some(ConnectRequest::Serial("ABC123".into()))
        );
        assert_eq!(
            parse_connect_request(&["periscope".into(), "--connect=192.168.1.5:5555".into()]),
            Some(ConnectRequest::Serial("192.168.1.5:5555".into()))
        );
    }
}
