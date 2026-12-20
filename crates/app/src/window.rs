use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use periscope_adb::{AdbClient, Device, DeviceState};
use periscope_scrcpy_proto::keycodes::*;
use periscope_scrcpy_proto::{
    AudioCodec, ControlMessage, CopyKey, KeyAction, MotionAction, MouseButtons, Position,
    VideoCodec, POINTER_ID_MOUSE,
};

use crate::config::{AppSettings, Preset};
use crate::keymap::key_event_to_control;
use crate::media::{AudioPipeline, VideoPipeline};
use crate::session::{start_session, SessionEvent, SessionHandle};

const RESOURCE_PREFIX: &str = "/io/github/thedreamty/Periscope";

struct AppState {
    settings: AppSettings,
    rt: tokio::runtime::Handle,
    session: Option<SessionHandle>,
    active_serial: Option<String>,
    active_codec: Option<VideoCodec>,
    video_pipeline: Option<VideoPipeline>,
    audio_pipeline: Option<AudioPipeline>,
    video_size: (u32, u32),
    pointer_down: bool,
    screen_off: bool,
    preset_buttons: Vec<(Preset, gtk4::Button)>,
}

impl AppState {
    fn adb(&self) -> AdbClient {
        AdbClient::new(self.settings.adb_path.clone())
    }

    fn send_control(&self, msg: ControlMessage) {
        if let Some(session) = &self.session {
            session.send(msg);
        }
    }

    fn send_key_tap(&self, keycode: i32) {
        self.send_control(ControlMessage::InjectKeycode {
            action: KeyAction::Down,
            keycode,
            repeat: 0,
            meta_state: 0,
        });
        self.send_control(ControlMessage::InjectKeycode {
            action: KeyAction::Up,
            keycode,
            repeat: 0,
            meta_state: 0,
        });
    }

    fn map_to_device(&self, widget: &gtk4::Picture, x: f64, y: f64) -> Option<Position> {
        let (vw, vh) = self.video_size;
        if vw == 0 || vh == 0 {
            return None;
        }
        let ww = widget.width() as f64;
        let wh = widget.height() as f64;
        if ww <= 0.0 || wh <= 0.0 {
            return None;
        }

        let video_aspect = vw as f64 / vh as f64;
        let widget_aspect = ww / wh;

        let (render_w, render_h, offset_x, offset_y) = if widget_aspect > video_aspect {
            let rh = wh;
            let rw = rh * video_aspect;
            (rw, rh, (ww - rw) * 0.5, 0.0)
        } else {
            let rw = ww;
            let rh = rw / video_aspect;
            (rw, rh, 0.0, (wh - rh) * 0.5)
        };

        let rel_x = (x - offset_x) / render_w;
        let rel_y = (y - offset_y) / render_h;
        if !(0.0..=1.0).contains(&rel_x) || !(0.0..=1.0).contains(&rel_y) {
            return None;
        }

        let dx = (rel_x * vw as f64).round().clamp(0.0, (vw - 1) as f64) as i32;
        let dy = (rel_y * vh as f64).round().clamp(0.0, (vh - 1) as f64) as i32;

        Some(Position {
            x: dx,
            y: dy,
            screen_width: vw.min(u16::MAX as u32) as u16,
            screen_height: vh.min(u16::MAX as u32) as u16,
        })
    }

    fn update_preset_styles(&self) {
        for (preset, btn) in &self.preset_buttons {
            if *preset == self.settings.active_preset {
                btn.add_css_class("preset-active");
            } else {
                btn.remove_css_class("preset-active");
            }
        }
    }
}

pub struct PeriscopeWindow {
    pub window: adw::ApplicationWindow,
}

impl PeriscopeWindow {
    pub fn new(app: &adw::Application, rt: tokio::runtime::Handle) -> Self {
        let win_builder = gtk4::Builder::from_resource(&format!("{RESOURCE_PREFIX}/ui/window.ui"));
        let window: adw::ApplicationWindow = win_builder.object("window").expect("window missing");
        let toast_overlay: adw::ToastOverlay = win_builder
            .object("toast_overlay")
            .expect("toast_overlay missing");
        let view_stack: adw::ViewStack = win_builder
            .object("view_stack")
            .expect("view_stack missing");

        let dev_builder =
            gtk4::Builder::from_resource(&format!("{RESOURCE_PREFIX}/ui/devices_view.ui"));
        let devices_view: adw::ToolbarView = dev_builder
            .object("devices_view")
            .expect("devices_view missing");
        let presets_box: gtk4::FlowBox = dev_builder
            .object("presets_box")
            .expect("presets_box missing");
        let devices_group: adw::PreferencesGroup = dev_builder
            .object("devices_group")
            .expect("devices_group missing");
        let devices_list: gtk4::ListBox = dev_builder
            .object("devices_list")
            .expect("devices_list missing");
        let device_count_label: gtk4::Label = dev_builder
            .object("device_count_label")
            .expect("device_count_label missing");
        let empty_status: adw::StatusPage = dev_builder
            .object("empty_status")
            .expect("empty_status missing");
        let refresh_button: gtk4::Button = dev_builder
            .object("refresh_button")
            .expect("refresh_button missing");
        let wireless_button: gtk4::Button = dev_builder
            .object("wireless_button")
            .expect("wireless_button missing");
        let empty_wireless_button: gtk4::Button = dev_builder
            .object("empty_wireless_button")
            .expect("empty_wireless_button missing");
        let empty_refresh_button: gtk4::Button = dev_builder
            .object("empty_refresh_button")
            .expect("empty_refresh_button missing");

        let ses_builder =
            gtk4::Builder::from_resource(&format!("{RESOURCE_PREFIX}/ui/session_view.ui"));
        let session_view: adw::ToolbarView = ses_builder
            .object("session_view")
            .expect("session_view missing");
        let disconnect_button: gtk4::Button = ses_builder
            .object("disconnect_button")
            .expect("disconnect_button missing");
        let session_title_label: gtk4::Label = ses_builder
            .object("session_title_label")
            .expect("session_title_label missing");
        let stream_badge: gtk4::Label = ses_builder
            .object("stream_badge")
            .expect("stream_badge missing");
        let fullscreen_button: gtk4::ToggleButton = ses_builder
            .object("fullscreen_button")
            .expect("fullscreen_button missing");
        let screenshot_button: gtk4::Button = ses_builder
            .object("screenshot_button")
            .expect("screenshot_button missing");
        let mute_button: gtk4::ToggleButton = ses_builder
            .object("mute_button")
            .expect("mute_button missing");
        let video_picture: gtk4::Picture = ses_builder
            .object("video_picture")
            .expect("video_picture missing");
        let connecting_overlay: gtk4::Box = ses_builder
            .object("connecting_overlay")
            .expect("connecting_overlay missing");
        let connecting_label: gtk4::Label = ses_builder
            .object("connecting_label")
            .expect("connecting_label missing");
        let btn_back: gtk4::Button = ses_builder.object("btn_back").expect("btn_back missing");
        let btn_home: gtk4::Button = ses_builder.object("btn_home").expect("btn_home missing");
        let btn_recents: gtk4::Button = ses_builder
            .object("btn_recents")
            .expect("btn_recents missing");
        let btn_screen_off: gtk4::ToggleButton = ses_builder
            .object("btn_screen_off")
            .expect("btn_screen_off missing");
        let btn_rotate: gtk4::Button = ses_builder
            .object("btn_rotate")
            .expect("btn_rotate missing");
        let btn_vol_down: gtk4::Button = ses_builder
            .object("btn_vol_down")
            .expect("btn_vol_down missing");
        let btn_vol_up: gtk4::Button = ses_builder
            .object("btn_vol_up")
            .expect("btn_vol_up missing");
        let btn_notifications: gtk4::Button = ses_builder
            .object("btn_notifications")
            .expect("btn_notifications missing");
        let btn_clipboard: gtk4::Button = ses_builder
            .object("btn_clipboard")
            .expect("btn_clipboard missing");

        view_stack.add_named(&devices_view, Some("devices"));
        view_stack.add_named(&session_view, Some("session"));
        view_stack.set_visible_child_name("devices");
        window.set_application(Some(app));

        let settings = AppSettings::load();
        let state = Rc::new(RefCell::new(AppState {
            settings,
            rt,
            session: None,
            active_serial: None,
            active_codec: None,
            video_pipeline: None,
            audio_pipeline: None,
            video_size: (0, 0),
            pointer_down: false,
            screen_off: false,
            preset_buttons: Vec::new(),
        }));

        // Populate quick presets bar.
        for preset in Preset::all() {
            let content = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
            let icon = gtk4::Image::from_icon_name(preset.icon_name());
            let label = gtk4::Label::new(Some(preset.label()));
            content.append(&icon);
            content.append(&label);

            let btn = gtk4::Button::builder().child(&content).build();
            btn.add_css_class("preset-button");

            let state_clone = state.clone();
            let toast_clone = toast_overlay.clone();
            btn.connect_clicked(move |_| {
                {
                    let mut st = state_clone.borrow_mut();
                    preset.apply(&mut st.settings);
                    st.settings.save();
                    st.update_preset_styles();
                }
                show_toast(&toast_clone, &format!("Preset: {}", preset.label()));
            });

            presets_box.insert(&btn, -1);
            state.borrow_mut().preset_buttons.push((preset, btn));
        }
        state.borrow().update_preset_styles();

        // Helper closure to refresh device list.
        let ui_refresh = {
            let state = state.clone();
            let devices_list = devices_list.clone();
            let devices_group = devices_group.clone();
            let empty_status = empty_status.clone();
            let device_count_label = device_count_label.clone();
            let toast_overlay = toast_overlay.clone();
            let view_stack = view_stack.clone();
            let session_title_label = session_title_label.clone();
            let stream_badge = stream_badge.clone();
            let connecting_overlay = connecting_overlay.clone();
            let connecting_label = connecting_label.clone();
            let video_picture = video_picture.clone();
            let btn_screen_off = btn_screen_off.clone();
            let mute_button = mute_button.clone();

            Rc::new(move || {
                let (adb, rt) = {
                    let st = state.borrow();
                    (st.adb(), st.rt.clone())
                };
                let (tx, rx) = async_channel::bounded(1);
                rt.spawn(async move {
                    let res = adb.list_devices().await;
                    let _ = tx.send(res).await;
                });

                let state = state.clone();
                let devices_list = devices_list.clone();
                let devices_group = devices_group.clone();
                let empty_status = empty_status.clone();
                let device_count_label = device_count_label.clone();
                let toast_overlay = toast_overlay.clone();
                let view_stack = view_stack.clone();
                let session_title_label = session_title_label.clone();
                let stream_badge = stream_badge.clone();
                let connecting_overlay = connecting_overlay.clone();
                let connecting_label = connecting_label.clone();
                let video_picture = video_picture.clone();
                let btn_screen_off = btn_screen_off.clone();
                let mute_button = mute_button.clone();

                glib::spawn_future_local(async move {
                    let Ok(result) = rx.recv().await else {
                        return;
                    };
                    match result {
                        Ok(devices) => {
                            while let Some(child) = devices_list.first_child() {
                                devices_list.remove(&child);
                            }

                            let count = devices.len();
                            devices_group.set_visible(count > 0);
                            empty_status.set_visible(count == 0);
                            device_count_label.set_label(&match count {
                                0 => String::new(),
                                1 => "1 device".to_string(),
                                n => format!("{n} devices"),
                            });

                            for device in devices {
                                let row = build_device_row(
                                    &device,
                                    state.clone(),
                                    toast_overlay.clone(),
                                    view_stack.clone(),
                                    session_title_label.clone(),
                                    stream_badge.clone(),
                                    connecting_overlay.clone(),
                                    connecting_label.clone(),
                                    video_picture.clone(),
                                    btn_screen_off.clone(),
                                    mute_button.clone(),
                                );
                                devices_list.append(&row);
                            }
                        }
                        Err(err) => {
                            devices_group.set_visible(false);
                            empty_status.set_visible(true);
                            device_count_label.set_label("");
                            show_toast(&toast_overlay, &format!("ADB error: {err}"));
                        }
                    }
                });
            })
        };

        // Initial scan + periodic background refresh while on the devices page.
        ui_refresh();
        {
            let ui_refresh = ui_refresh.clone();
            let view_stack = view_stack.clone();
            glib::timeout_add_local(Duration::from_secs(3), move || {
                if view_stack.visible_child_name().as_deref() == Some("devices") {
                    ui_refresh();
                }
                glib::ControlFlow::Continue
            });
        }

        // Refresh & wireless buttons.
        for btn in [&refresh_button, &empty_refresh_button] {
            let ui_refresh = ui_refresh.clone();
            btn.connect_clicked(move |_| ui_refresh());
        }
        for btn in [&wireless_button, &empty_wireless_button] {
            let window = window.clone();
            let state = state.clone();
            let toast_overlay = toast_overlay.clone();
            let ui_refresh = ui_refresh.clone();
            btn.connect_clicked(move |_| {
                open_wireless_dialog(
                    &window,
                    state.clone(),
                    toast_overlay.clone(),
                    ui_refresh.clone(),
                );
            });
        }

        // Disconnect button.
        {
            let state = state.clone();
            let view_stack = view_stack.clone();
            let video_picture = video_picture.clone();
            let window = window.clone();
            let fullscreen_button = fullscreen_button.clone();
            disconnect_button.connect_clicked(move |_| {
                stop_active_session(&state, &video_picture);
                if fullscreen_button.is_active() {
                    fullscreen_button.set_active(false);
                    window.unfullscreen();
                }
                view_stack.set_visible_child_name("devices");
            });
        }

        // Fullscreen toggle + F11 shortcut.
        {
            let window_clone = window.clone();
            fullscreen_button.connect_toggled(move |btn| {
                if btn.is_active() {
                    window_clone.fullscreen();
                    btn.set_icon_name("view-restore-symbolic");
                } else {
                    window_clone.unfullscreen();
                    btn.set_icon_name("view-fullscreen-symbolic");
                }
            });
        }

        // Mute audio toggle.
        {
            let state = state.clone();
            mute_button.connect_toggled(move |btn| {
                let muted = btn.is_active();
                btn.set_icon_name(if muted {
                    "audio-volume-muted-symbolic"
                } else {
                    "audio-volume-high-symbolic"
                });
                if let Some(audio) = &state.borrow().audio_pipeline {
                    audio.set_muted(muted);
                }
            });
        }

        // Screenshot button.
        {
            let state = state.clone();
            let toast_overlay = toast_overlay.clone();
            screenshot_button.connect_clicked(move |_| {
                let Some(serial) = state.borrow().active_serial.clone() else {
                    return;
                };
                let (adb, rt) = {
                    let st = state.borrow();
                    (st.adb(), st.rt.clone())
                };
                let (tx, rx) = async_channel::bounded(1);
                rt.spawn(async move {
                    let res = adb.screenshot_png(&serial).await;
                    let _ = tx.send(res).await;
                });
                let toast_overlay = toast_overlay.clone();
                glib::spawn_future_local(async move {
                    let Ok(res) = rx.recv().await else {
                        return;
                    };
                    match res {
                        Ok(png) => match save_screenshot(&png) {
                            Ok(path) => show_toast(
                                &toast_overlay,
                                &format!(
                                    "Saved {}",
                                    path.file_name().unwrap_or_default().to_string_lossy()
                                ),
                            ),
                            Err(err) => show_toast(&toast_overlay, &format!("Save failed: {err}")),
                        },
                        Err(err) => {
                            show_toast(&toast_overlay, &format!("Screenshot failed: {err}"))
                        }
                    }
                });
            });
        }

        // Navigation & control bar actions.
        {
            let st = state.clone();
            btn_back.connect_clicked(move |_| {
                let s = st.borrow();
                s.send_control(ControlMessage::BackOrScreenOn {
                    action: KeyAction::Down,
                });
                s.send_control(ControlMessage::BackOrScreenOn {
                    action: KeyAction::Up,
                });
            });
        }
        {
            let st = state.clone();
            btn_home.connect_clicked(move |_| st.borrow().send_key_tap(AKEYCODE_HOME));
        }
        {
            let st = state.clone();
            btn_recents.connect_clicked(move |_| st.borrow().send_key_tap(AKEYCODE_APP_SWITCH));
        }
        {
            let st = state.clone();
            btn_screen_off.connect_toggled(move |btn| {
                let off = btn.is_active();
                let mut s = st.borrow_mut();
                s.screen_off = off;
                s.send_control(ControlMessage::SetDisplayPower { on: !off });
            });
        }
        {
            let st = state.clone();
            btn_rotate
                .connect_clicked(move |_| st.borrow().send_control(ControlMessage::RotateDevice));
        }
        {
            let st = state.clone();
            btn_vol_down.connect_clicked(move |_| st.borrow().send_key_tap(AKEYCODE_VOLUME_DOWN));
        }
        {
            let st = state.clone();
            btn_vol_up.connect_clicked(move |_| st.borrow().send_key_tap(AKEYCODE_VOLUME_UP));
        }
        {
            let st = state.clone();
            btn_notifications.connect_clicked(move |_| {
                st.borrow()
                    .send_control(ControlMessage::ExpandNotificationPanel);
            });
        }
        {
            let st = state.clone();
            let toast_overlay = toast_overlay.clone();
            btn_clipboard.connect_clicked(move |_| {
                st.borrow().send_control(ControlMessage::GetClipboard {
                    copy_key: CopyKey::Copy,
                });
                show_toast(&toast_overlay, "Requested clipboard from device");
            });
        }

        // Pointer click/drag/hover/scroll mapped precisely to the video rect.
        attach_input_controllers(&video_picture, state.clone(), fullscreen_button.clone());

        // Window actions (Preferences & About).
        let prefs_action = gio::ActionEntry::builder("preferences")
            .activate({
                let window = window.clone();
                let state = state.clone();
                move |_, _, _| open_preferences_dialog(&window, state.clone())
            })
            .build();
        let about_action = gio::ActionEntry::builder("about")
            .activate({
                let window = window.clone();
                move |_, _, _| show_about_dialog(&window)
            })
            .build();
        window.add_action_entries([prefs_action, about_action]);

        // Clean shutdown when closing the window.
        {
            let state = state.clone();
            let video_picture = video_picture.clone();
            window.connect_close_request(move |_| {
                stop_active_session(&state, &video_picture);
                glib::Propagation::Proceed
            });
        }

        Self { window }
    }

    pub fn present(&self) {
        self.window.present();
    }
}

#[allow(clippy::too_many_arguments)]
fn build_device_row(
    device: &Device,
    state: Rc<RefCell<AppState>>,
    toast_overlay: adw::ToastOverlay,
    view_stack: adw::ViewStack,
    session_title_label: gtk4::Label,
    stream_badge: gtk4::Label,
    connecting_overlay: gtk4::Box,
    connecting_label: gtk4::Label,
    video_picture: gtk4::Picture,
    btn_screen_off: gtk4::ToggleButton,
    mute_button: gtk4::ToggleButton,
) -> adw::ActionRow {
    let icon_name = if device.is_wireless {
        "network-wireless-symbolic"
    } else {
        "phone-symbolic"
    };

    let row = adw::ActionRow::builder()
        .title(device.display_name())
        .subtitle(&device.serial)
        .build();
    row.add_prefix(&gtk4::Image::from_icon_name(icon_name));

    let badge = gtk4::Label::new(Some(device.state.label()));
    badge.set_valign(gtk4::Align::Center);
    badge.add_css_class("device-status-badge");
    match device.state {
        DeviceState::Online => badge.add_css_class("device-status-online"),
        DeviceState::Unauthorized => badge.add_css_class("device-status-warning"),
        _ => badge.add_css_class("device-status-offline"),
    }
    row.add_suffix(&badge);

    let mirror_btn = gtk4::Button::builder()
        .label("Mirror")
        .valign(gtk4::Align::Center)
        .sensitive(device.state.is_online())
        .build();
    mirror_btn.add_css_class("suggested-action");
    mirror_btn.add_css_class("pill");

    let serial = device.serial.clone();
    let display_name = device.display_name();
    mirror_btn.connect_clicked(move |_| {
        launch_session(
            serial.clone(),
            display_name.clone(),
            state.clone(),
            toast_overlay.clone(),
            view_stack.clone(),
            session_title_label.clone(),
            stream_badge.clone(),
            connecting_overlay.clone(),
            connecting_label.clone(),
            video_picture.clone(),
            btn_screen_off.clone(),
            mute_button.clone(),
        );
    });
    row.add_suffix(&mirror_btn);
    row.set_activatable_widget(Some(&mirror_btn));

    row
}

#[allow(clippy::too_many_arguments)]
fn launch_session(
    serial: String,
    display_name: String,
    state: Rc<RefCell<AppState>>,
    toast_overlay: adw::ToastOverlay,
    view_stack: adw::ViewStack,
    session_title_label: gtk4::Label,
    stream_badge: gtk4::Label,
    connecting_overlay: gtk4::Box,
    connecting_label: gtk4::Label,
    video_picture: gtk4::Picture,
    btn_screen_off: gtk4::ToggleButton,
    mute_button: gtk4::ToggleButton,
) {
    stop_active_session(&state, &video_picture);

    let (adb, rt, server_jar, options, turn_screen_off) = {
        let st = state.borrow();
        (
            st.adb(),
            st.rt.clone(),
            st.settings.scrcpy_server_path.clone(),
            st.settings.to_server_options(),
            st.settings.turn_screen_off,
        )
    };

    session_title_label.set_label(&display_name);
    stream_badge.set_label("Connecting…");
    connecting_label.set_label("Pushing scrcpy-server…");
    connecting_overlay.set_visible(true);
    btn_screen_off.set_active(turn_screen_off && options.control);
    view_stack.set_visible_child_name("session");
    video_picture.grab_focus();

    let (event_tx, event_rx) = async_channel::unbounded();
    let handle = start_session(
        &rt,
        adb,
        serial.clone(),
        server_jar,
        options,
        turn_screen_off,
        event_tx,
    );

    {
        let mut st = state.borrow_mut();
        st.session = Some(handle);
        st.active_serial = Some(serial);
        st.video_size = (0, 0);
        st.screen_off = turn_screen_off;
    }

    glib::spawn_future_local(async move {
        while let Ok(event) = event_rx.recv().await {
            match event {
                SessionEvent::Status(msg) => {
                    connecting_label.set_label(&msg);
                }
                SessionEvent::Connected {
                    device_name,
                    video_codec,
                    audio_enabled,
                } => {
                    if !device_name.is_empty() {
                        session_title_label.set_label(&device_name);
                    }
                    stream_badge.set_label(video_codec.display_name());
                    match VideoPipeline::new(video_codec) {
                        Ok(vp) => {
                            video_picture.set_paintable(Some(&vp.paintable()));
                            state.borrow_mut().video_pipeline = Some(vp);
                            state.borrow_mut().active_codec = Some(video_codec);
                        }
                        Err(err) => {
                            show_toast(&toast_overlay, &format!("Video pipeline error: {err}"));
                        }
                    }

                    if audio_enabled {
                        match AudioPipeline::new(AudioCodec::Opus) {
                            Ok(ap) => {
                                ap.set_muted(mute_button.is_active());
                                state.borrow_mut().audio_pipeline = Some(ap);
                            }
                            Err(err) => {
                                show_toast(&toast_overlay, &format!("Audio disabled: {err}"));
                            }
                        }
                    }
                    connecting_overlay.set_visible(false);
                }
                SessionEvent::VideoSize { width, height } => {
                    let mut st = state.borrow_mut();
                    st.video_size = (width, height);
                    let codec_label = st
                        .active_codec
                        .map(|c| c.display_name())
                        .unwrap_or("Stream");
                    stream_badge.set_label(&format!("{width}×{height} · {codec_label}"));
                }
                SessionEvent::VideoPacket {
                    data,
                    config,
                    key_frame,
                } => {
                    if let Some(vp) = &mut state.borrow_mut().video_pipeline {
                        vp.push_packet(data, config, key_frame);
                    }
                }
                SessionEvent::AudioPacket { data, config } => {
                    if let Some(ap) = &mut state.borrow_mut().audio_pipeline {
                        ap.push_packet(data, config);
                    }
                }
                SessionEvent::AudioDisabled => {
                    if let Some(ap) = state.borrow_mut().audio_pipeline.take() {
                        ap.stop();
                    }
                }
                SessionEvent::DeviceClipboard(text) => {
                    if let Some(display) = gdk::Display::default() {
                        display.clipboard().set_text(&text);
                    }
                }
                SessionEvent::Error(err) => {
                    show_toast(&toast_overlay, &err);
                }
                SessionEvent::Closed => {
                    stop_active_session(&state, &video_picture);
                    connecting_overlay.set_visible(false);
                    view_stack.set_visible_child_name("devices");
                    break;
                }
            }
        }
    });
}

fn stop_active_session(state: &Rc<RefCell<AppState>>, video_picture: &gtk4::Picture) {
    let mut st = state.borrow_mut();
    if let Some(session) = st.session.take() {
        session.stop();
    }
    if let Some(vp) = st.video_pipeline.take() {
        vp.stop();
    }
    if let Some(ap) = st.audio_pipeline.take() {
        ap.stop();
    }
    st.active_serial = None;
    st.active_codec = None;
    st.video_size = (0, 0);
    st.pointer_down = false;
    video_picture.set_paintable(Option::<&gdk::Paintable>::None);
}

fn attach_input_controllers(
    video_picture: &gtk4::Picture,
    state: Rc<RefCell<AppState>>,
    fullscreen_button: gtk4::ToggleButton,
) {
    // Primary / secondary / middle click.
    let click = gtk4::GestureClick::builder().button(0).build();
    {
        let st = state.clone();
        let pic = video_picture.clone();
        click.connect_pressed(move |gesture, _n, x, y| {
            pic.grab_focus();
            let button = mouse_button_from_gtk(gesture.current_button());
            let mut s = st.borrow_mut();
            let Some(position) = s.map_to_device(&pic, x, y) else {
                return;
            };
            s.pointer_down = true;
            s.send_control(ControlMessage::InjectTouchEvent {
                action: MotionAction::Down,
                pointer_id: POINTER_ID_MOUSE,
                position,
                pressure: 1.0,
                action_button: button,
                buttons: button,
            });
        });
    }
    {
        let st = state.clone();
        let pic = video_picture.clone();
        click.connect_released(move |gesture, _n, x, y| {
            let button = mouse_button_from_gtk(gesture.current_button());
            let mut s = st.borrow_mut();
            let Some(position) = s.map_to_device(&pic, x, y) else {
                s.pointer_down = false;
                return;
            };
            s.pointer_down = false;
            s.send_control(ControlMessage::InjectTouchEvent {
                action: MotionAction::Up,
                pointer_id: POINTER_ID_MOUSE,
                position,
                pressure: 0.0,
                action_button: button,
                buttons: MouseButtons::NONE,
            });
        });
    }
    video_picture.add_controller(click);

    // Drag & hover motion.
    let motion = gtk4::EventControllerMotion::new();
    {
        let st = state.clone();
        let pic = video_picture.clone();
        motion.connect_motion(move |_, x, y| {
            let s = st.borrow();
            let Some(position) = s.map_to_device(&pic, x, y) else {
                return;
            };
            if s.pointer_down {
                s.send_control(ControlMessage::InjectTouchEvent {
                    action: MotionAction::Move,
                    pointer_id: POINTER_ID_MOUSE,
                    position,
                    pressure: 1.0,
                    action_button: MouseButtons::NONE,
                    buttons: MouseButtons::PRIMARY,
                });
            } else {
                s.send_control(ControlMessage::InjectTouchEvent {
                    action: MotionAction::HoverMove,
                    pointer_id: POINTER_ID_MOUSE,
                    position,
                    pressure: 0.0,
                    action_button: MouseButtons::NONE,
                    buttons: MouseButtons::NONE,
                });
            }
        });
    }
    video_picture.add_controller(motion);

    // Scroll wheel.
    let scroll = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::BOTH_AXES);
    {
        let st = state.clone();
        let pic = video_picture.clone();
        scroll.connect_scroll(move |_, dx, dy| {
            let s = st.borrow();
            let (vw, vh) = s.video_size;
            if vw == 0 || vh == 0 {
                return glib::Propagation::Proceed;
            }
            let _ = pic;
            let pos = Position {
                x: (vw / 2) as i32,
                y: (vh / 2) as i32,
                screen_width: vw.min(u16::MAX as u32) as u16,
                screen_height: vh.min(u16::MAX as u32) as u16,
            };
            s.send_control(ControlMessage::InjectScrollEvent {
                position: pos,
                h_scroll: (-dx as f32).clamp(-16.0, 16.0),
                v_scroll: (-dy as f32).clamp(-16.0, 16.0),
                buttons: MouseButtons::NONE,
            });
            glib::Propagation::Stop
        });
    }
    video_picture.add_controller(scroll);

    // Keyboard input + F11 fullscreen shortcut.
    let key_ctrl = gtk4::EventControllerKey::new();
    {
        let st = state.clone();
        let fs = fullscreen_button.clone();
        key_ctrl.connect_key_pressed(move |_, keyval, _keycode, modifier| {
            if keyval == gdk::Key::F11 {
                fs.set_active(!fs.is_active());
                return glib::Propagation::Stop;
            }
            if let Some(msg) = key_event_to_control(keyval, modifier, KeyAction::Down) {
                st.borrow().send_control(msg);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    {
        let st = state;
        key_ctrl.connect_key_released(move |_, keyval, _keycode, modifier| {
            if let Some(msg) = key_event_to_control(keyval, modifier, KeyAction::Up) {
                st.borrow().send_control(msg);
            }
        });
    }
    video_picture.add_controller(key_ctrl);
}

fn mouse_button_from_gtk(button: u32) -> MouseButtons {
    match button {
        1 => MouseButtons::PRIMARY,
        2 => MouseButtons::TERTIARY,
        3 => MouseButtons::SECONDARY,
        _ => MouseButtons::NONE,
    }
}

fn open_wireless_dialog(
    parent: &adw::ApplicationWindow,
    state: Rc<RefCell<AppState>>,
    toast_overlay: adw::ToastOverlay,
    ui_refresh: Rc<dyn Fn()>,
) {
    let builder = gtk4::Builder::from_resource(&format!("{RESOURCE_PREFIX}/ui/wireless_dialog.ui"));
    let dialog: adw::Dialog = builder
        .object("wireless_dialog")
        .expect("wireless_dialog missing");
    let connect_address_row: adw::EntryRow = builder
        .object("connect_address_row")
        .expect("connect_address_row missing");
    let connect_button: gtk4::Button = builder
        .object("connect_button")
        .expect("connect_button missing");
    let pair_address_row: adw::EntryRow = builder
        .object("pair_address_row")
        .expect("pair_address_row missing");
    let pair_code_row: adw::EntryRow = builder
        .object("pair_code_row")
        .expect("pair_code_row missing");
    let pair_button: gtk4::Button = builder.object("pair_button").expect("pair_button missing");

    {
        let state = state.clone();
        let toast_overlay = toast_overlay.clone();
        let ui_refresh = ui_refresh.clone();
        let dialog = dialog.clone();
        connect_button.connect_clicked(move |_| {
            let addr = connect_address_row.text().trim().to_string();
            if addr.is_empty() {
                return;
            }
            let (adb, rt) = {
                let st = state.borrow();
                (st.adb(), st.rt.clone())
            };
            let (tx, rx) = async_channel::bounded(1);
            rt.spawn(async move {
                let res = adb.connect(&addr).await;
                let _ = tx.send(res).await;
            });
            let toast_overlay = toast_overlay.clone();
            let ui_refresh = ui_refresh.clone();
            let dialog = dialog.clone();
            glib::spawn_future_local(async move {
                let Ok(res) = rx.recv().await else {
                    return;
                };
                match res {
                    Ok(msg) => {
                        show_toast(&toast_overlay, &msg);
                        ui_refresh();
                        dialog.close();
                    }
                    Err(err) => show_toast(&toast_overlay, &format!("Connect failed: {err}")),
                }
            });
        });
    }

    {
        pair_button.connect_clicked(move |_| {
            let addr = pair_address_row.text().trim().to_string();
            let code = pair_code_row.text().trim().to_string();
            if addr.is_empty() || code.is_empty() {
                return;
            }
            let (adb, rt) = {
                let st = state.borrow();
                (st.adb(), st.rt.clone())
            };
            let (tx, rx) = async_channel::bounded(1);
            rt.spawn(async move {
                let res = adb.pair(&addr, &code).await;
                let _ = tx.send(res).await;
            });
            let toast_overlay = toast_overlay.clone();
            let ui_refresh = ui_refresh.clone();
            glib::spawn_future_local(async move {
                let Ok(res) = rx.recv().await else {
                    return;
                };
                match res {
                    Ok(msg) => {
                        show_toast(&toast_overlay, &msg);
                        ui_refresh();
                    }
                    Err(err) => show_toast(&toast_overlay, &format!("Pair failed: {err}")),
                }
            });
        });
    }

    dialog.present(Some(parent));
}

fn open_preferences_dialog(parent: &adw::ApplicationWindow, state: Rc<RefCell<AppState>>) {
    let builder =
        gtk4::Builder::from_resource(&format!("{RESOURCE_PREFIX}/ui/preferences_dialog.ui"));
    let dialog: adw::PreferencesDialog = builder
        .object("preferences_dialog")
        .expect("preferences_dialog missing");

    let video_codec_row: adw::ComboRow = builder.object("video_codec_row").unwrap();
    let max_size_row: adw::SpinRow = builder.object("max_size_row").unwrap();
    let bitrate_row: adw::SpinRow = builder.object("bitrate_row").unwrap();
    let max_fps_row: adw::SpinRow = builder.object("max_fps_row").unwrap();
    let audio_row: adw::SwitchRow = builder.object("audio_row").unwrap();
    let turn_screen_off_row: adw::SwitchRow = builder.object("turn_screen_off_row").unwrap();
    let stay_awake_row: adw::SwitchRow = builder.object("stay_awake_row").unwrap();
    let show_touches_row: adw::SwitchRow = builder.object("show_touches_row").unwrap();
    let clipboard_autosync_row: adw::SwitchRow = builder.object("clipboard_autosync_row").unwrap();
    let power_off_on_close_row: adw::SwitchRow = builder.object("power_off_on_close_row").unwrap();
    let server_path_row: adw::EntryRow = builder.object("server_path_row").unwrap();
    let adb_path_row: adw::EntryRow = builder.object("adb_path_row").unwrap();

    // Populate current values.
    {
        let st = state.borrow();
        let codec_idx = VideoCodec::all()
            .iter()
            .position(|c| *c == st.settings.video_codec())
            .unwrap_or(0) as u32;
        video_codec_row.set_selected(codec_idx);
        max_size_row.set_value(st.settings.max_size as f64);
        bitrate_row.set_value(st.settings.bitrate_mbps as f64);
        max_fps_row.set_value(st.settings.max_fps as f64);
        audio_row.set_active(st.settings.audio);
        turn_screen_off_row.set_active(st.settings.turn_screen_off);
        stay_awake_row.set_active(st.settings.stay_awake);
        show_touches_row.set_active(st.settings.show_touches);
        clipboard_autosync_row.set_active(st.settings.clipboard_autosync);
        power_off_on_close_row.set_active(st.settings.power_off_on_close);
        server_path_row.set_text(&st.settings.scrcpy_server_path);
        adb_path_row.set_text(&st.settings.adb_path);
    }

    // Save changes when dialog closes.
    dialog.connect_closed(move |_| {
        let mut st = state.borrow_mut();
        let idx = video_codec_row.selected() as usize;
        if let Some(codec) = VideoCodec::all().get(idx) {
            st.settings.video_codec = codec.as_str().to_string();
        }
        st.settings.max_size = max_size_row.value() as u32;
        st.settings.bitrate_mbps = bitrate_row.value() as u32;
        st.settings.max_fps = max_fps_row.value() as u32;
        st.settings.audio = audio_row.is_active();
        st.settings.turn_screen_off = turn_screen_off_row.is_active();
        st.settings.stay_awake = stay_awake_row.is_active();
        st.settings.show_touches = show_touches_row.is_active();
        st.settings.clipboard_autosync = clipboard_autosync_row.is_active();
        st.settings.power_off_on_close = power_off_on_close_row.is_active();
        let server_path = server_path_row.text().trim().to_string();
        if !server_path.is_empty() {
            st.settings.scrcpy_server_path = server_path;
        }
        let adb_path = adb_path_row.text().trim().to_string();
        if !adb_path.is_empty() {
            st.settings.adb_path = adb_path;
        }
        st.settings.save();
    });

    dialog.present(Some(parent));
}

fn show_about_dialog(parent: &adw::ApplicationWindow) {
    let about = adw::AboutDialog::builder()
        .application_name("Periscope")
        .application_icon("io.github.thedreamty.Periscope")
        .version(env!("CARGO_PKG_VERSION"))
        .developer_name("Dreamty")
        .license_type(gtk4::License::MitX11)
        .website("https://github.com/thedreamty/periscope")
        .issue_url("https://github.com/thedreamty/periscope/issues")
        .comments("Native GNOME Android screen mirroring and control powered by scrcpy-server and GStreamer.")
        .build();
    about.present(Some(parent));
}

fn show_toast(overlay: &adw::ToastOverlay, message: &str) {
    let toast = adw::Toast::builder().title(message).timeout(3).build();
    overlay.add_toast(toast);
}

fn save_screenshot(png_bytes: &[u8]) -> Result<PathBuf, std::io::Error> {
    let dir = std::env::var_os("XDG_PICTURES_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Pictures")))
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&dir)?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("Periscope-{ts}.png"));
    std::fs::write(&path, png_bytes)?;
    Ok(path)
}
