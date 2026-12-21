use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use periscope_adb::{group_devices, AdbClient, Device, DeviceGroup, DeviceState};
use periscope_scrcpy_proto::keycodes::*;
use periscope_scrcpy_proto::{
    AudioCodec, ControlMessage, CopyKey, KeyAction, MotionAction, MouseButtons, Position,
    VideoCodec, POINTER_ID_MOUSE,
};

use crate::config::{AppSettings, AudioMode, DeviceProfile, Preset, RecordFormat};
use crate::deps::{self, DepStatus};
use crate::i18n::{self, device_count_label, tr, Language};
use crate::keymap::key_event_to_control;
use crate::media::{AudioPipeline, RecorderPipeline, VideoPipeline};
use crate::qr;
use crate::session::{start_session, SessionEvent, SessionHandle};
use crate::tray::{self, InstallResult, TrayStatus};
use crate::updater::{self, UpdateStatus, RELEASES_PAGE_URL};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectRequest {
    Serial(String),
    Last,
}

const RESOURCE_PREFIX: &str = "/io/github/thedreamty/Periscope";

type RefreshFn = Rc<dyn Fn()>;
type RefreshSlot = Rc<RefCell<Option<RefreshFn>>>;

struct AppState {
    settings: AppSettings,
    rt: tokio::runtime::Handle,
    devices: Vec<Device>,
    hw_serials: HashMap<String, String>,
    battery_levels: HashMap<String, u8>,
    session: Option<SessionHandle>,
    active_serial: Option<String>,
    active_is_wireless: bool,
    active_codec: Option<VideoCodec>,
    video_pipeline: Option<VideoPipeline>,
    audio_pipeline: Option<AudioPipeline>,
    recorder: Option<(RecorderPipeline, PathBuf)>,
    video_size: (u32, u32),
    active_buttons: i32,
    last_cursor: Option<(f64, f64)>,
    last_drag_pos: Option<Position>,
    screen_off: bool,
    user_requested_disconnect: bool,
    reconnect_attempts: u8,
    preset_buttons: Vec<(Preset, gtk4::Button)>,
    pending_update: Option<SelfUpdateInfo>,
    update_ready_target: Option<PathBuf>,
}

impl AppState {
    fn hw_serial_for(&self, serial: &str) -> Option<String> {
        self.hw_serials
            .get(serial)
            .cloned()
            .or_else(|| {
                self.devices
                    .iter()
                    .find(|d| d.serial == serial)
                    .and_then(Device::inferred_hw_serial)
            })
            .or_else(|| {
                self.settings
                    .recent_devices
                    .iter()
                    .find(|d| d.serial == serial)
                    .and_then(|d| d.hardware_serial.clone())
            })
    }

    fn adb(&self) -> AdbClient {
        AdbClient::new(self.settings.adb_path.clone())
    }

    fn transport_label(&self) -> &'static str {
        if self.active_is_wireless {
            "Wi-Fi"
        } else {
            "USB"
        }
    }

    fn online_usb_devices(&self) -> Vec<Device> {
        self.devices
            .iter()
            .filter(|d| !d.is_wireless && d.state.is_online())
            .cloned()
            .collect()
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

    fn map_to_device_inner(
        &self,
        widget: &gtk4::Picture,
        x: f64,
        y: f64,
        clamp: bool,
    ) -> Option<Position> {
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

        let raw_x = (x - offset_x) / render_w;
        let raw_y = (y - offset_y) / render_h;
        if !clamp && (!(0.0..=1.0).contains(&raw_x) || !(0.0..=1.0).contains(&raw_y)) {
            return None;
        }

        let rel_x = raw_x.clamp(0.0, 1.0);
        let rel_y = raw_y.clamp(0.0, 1.0);
        let dx = (rel_x * vw as f64).round().clamp(0.0, (vw - 1) as f64) as i32;
        let dy = (rel_y * vh as f64).round().clamp(0.0, (vh - 1) as f64) as i32;

        Some(Position {
            x: dx,
            y: dy,
            screen_width: vw.min(u16::MAX as u32) as u16,
            screen_height: vh.min(u16::MAX as u32) as u16,
        })
    }

    fn map_to_device(&self, widget: &gtk4::Picture, x: f64, y: f64) -> Option<Position> {
        self.map_to_device_inner(widget, x, y, false)
    }

    fn map_to_device_clamped(&self, widget: &gtk4::Picture, x: f64, y: f64) -> Option<Position> {
        self.map_to_device_inner(widget, x, y, true)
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
    state: Rc<RefCell<AppState>>,
    session_ui: SessionUi,
}

#[derive(Clone)]
struct SessionUi {
    toast_overlay: adw::ToastOverlay,
    view_stack: adw::ViewStack,
    session_title_label: gtk4::Label,
    stream_badge: gtk4::Label,
    connecting_overlay: gtk4::Box,
    connecting_label: gtk4::Label,
    video_picture: gtk4::Picture,
    btn_screen_off: gtk4::ToggleButton,
    mute_button: gtk4::ToggleButton,
    btn_record: gtk4::ToggleButton,
    rec_timer_label: gtk4::Label,
    deps_ui: DepsUi,
}

#[derive(Clone)]
struct SelfUpdateInfo {
    version: String,
    appimage_url: String,
    sha256_url: String,
    target: PathBuf,
}

#[derive(Clone)]
struct DepsUi {
    group: adw::PreferencesGroup,
    download_all_button: gtk4::Button,
    adb_row: adw::ActionRow,
    adb_button: gtk4::Button,
    server_row: adw::ActionRow,
    server_button: gtk4::Button,
}

fn device_state_label(state: &DeviceState) -> &str {
    match state {
        DeviceState::Online => tr("Ready", "Готово"),
        DeviceState::Unauthorized => tr("Unauthorized", "Нет доступа"),
        DeviceState::NoPermissions => tr("No permissions", "Нет прав"),
        DeviceState::Offline => tr("Offline", "Офлайн"),
        DeviceState::Other(s) => s.as_str(),
    }
}

fn build_primary_menu() -> gio::Menu {
    let menu = gio::Menu::new();
    let section = gio::Menu::new();
    section.append(
        Some(tr("_Recordings Folder", "_Папка записей")),
        Some("win.open-recordings"),
    );
    section.append(
        Some(tr("_Preferences", "_Настройки")),
        Some("win.preferences"),
    );
    section.append(
        Some(tr("_Check for Updates", "_Проверить обновления")),
        Some("win.check-updates"),
    );
    section.append(
        Some(tr("_About Periscope", "_О программе")),
        Some("win.about"),
    );
    menu.append_section(None, &section);
    menu
}

fn localize_static_ui(
    dev_builder: &gtk4::Builder,
    ses_builder: &gtk4::Builder,
    menu_button: &gtk4::MenuButton,
) {
    let refresh_button: gtk4::Button = dev_builder.object("refresh_button").unwrap();
    refresh_button.set_tooltip_text(Some(tr("Refresh", "Обновить")));

    let restart_adb_button: gtk4::Button = dev_builder.object("restart_adb_button").unwrap();
    restart_adb_button.set_tooltip_text(Some(tr("Restart ADB", "Перезапустить ADB")));

    menu_button.set_menu_model(Some(&build_primary_menu()));

    let empty_status: adw::StatusPage = dev_builder.object("empty_status").unwrap();
    empty_status.set_title(tr("No Devices", "Нет устройств"));
    empty_status.set_description(Some(tr(
        "Connect over USB or Wi-Fi",
        "Подключите телефон по USB или Wi-Fi",
    )));

    let guide_refresh_button: gtk4::Button = dev_builder.object("guide_refresh_button").unwrap();
    guide_refresh_button.set_label(tr("Refresh", "Обновить"));
    let guide_restart_adb_button: gtk4::Button =
        dev_builder.object("guide_restart_adb_button").unwrap();
    guide_restart_adb_button.set_label(tr("Restart ADB", "Перезапустить ADB"));
    let guide_wifi_button: gtk4::Button = dev_builder.object("guide_wifi_button").unwrap();
    guide_wifi_button.set_tooltip_text(Some(tr("Connect over Wi-Fi", "Подключить по Wi-Fi")));

    let devices_group: adw::PreferencesGroup = dev_builder.object("devices_group").unwrap();
    devices_group.set_title(tr("Devices", "Устройства"));
    let wireless_button: gtk4::Button = dev_builder.object("wireless_button").unwrap();
    wireless_button.set_tooltip_text(Some(tr("Connect over Wi-Fi", "Подключить по Wi-Fi")));

    let presets_group: adw::PreferencesGroup = dev_builder.object("presets_group").unwrap();
    presets_group.set_title(tr("Presets", "Пресеты"));

    let disconnect_button: gtk4::Button = ses_builder.object("disconnect_button").unwrap();
    disconnect_button.set_tooltip_text(Some(tr("Back", "Назад")));
    let fullscreen_button: gtk4::ToggleButton = ses_builder.object("fullscreen_button").unwrap();
    fullscreen_button.set_tooltip_text(Some("F11"));
    let screenshot_button: gtk4::Button = ses_builder.object("screenshot_button").unwrap();
    screenshot_button.set_tooltip_text(Some(tr("Screenshot", "Скриншот")));
    let mute_button: gtk4::ToggleButton = ses_builder.object("mute_button").unwrap();
    mute_button.set_tooltip_text(Some(tr("Audio", "Звук")));

    let btn_back: gtk4::Button = ses_builder.object("btn_back").unwrap();
    btn_back.set_tooltip_text(Some(tr("Back", "Назад")));
    let btn_home: gtk4::Button = ses_builder.object("btn_home").unwrap();
    btn_home.set_tooltip_text(Some(tr("Home", "Домой")));
    let btn_recents: gtk4::Button = ses_builder.object("btn_recents").unwrap();
    btn_recents.set_tooltip_text(Some(tr("Recents", "Недавние")));
    let btn_screen_off: gtk4::ToggleButton = ses_builder.object("btn_screen_off").unwrap();
    btn_screen_off.set_tooltip_text(Some(tr("Screen", "Экран")));
    let btn_rotate: gtk4::Button = ses_builder.object("btn_rotate").unwrap();
    btn_rotate.set_tooltip_text(Some(tr("Rotate", "Поворот")));
    let btn_vol_down: gtk4::Button = ses_builder.object("btn_vol_down").unwrap();
    btn_vol_down.set_tooltip_text(Some(tr("Volume -", "Тише")));
    let btn_vol_up: gtk4::Button = ses_builder.object("btn_vol_up").unwrap();
    btn_vol_up.set_tooltip_text(Some(tr("Volume +", "Громче")));
    let btn_notifications: gtk4::Button = ses_builder.object("btn_notifications").unwrap();
    btn_notifications.set_tooltip_text(Some(tr("Notifications", "Уведомления")));
    let btn_clipboard: gtk4::Button = ses_builder.object("btn_clipboard").unwrap();
    btn_clipboard.set_tooltip_text(Some(tr("Clipboard", "Буфер обмена")));
    let btn_record: gtk4::ToggleButton = ses_builder.object("btn_record").unwrap();
    btn_record.set_tooltip_text(Some(tr("Record", "Запись")));
    let btn_recordings_folder: gtk4::Button = ses_builder.object("btn_recordings_folder").unwrap();
    btn_recordings_folder.set_tooltip_text(Some(tr("Recordings", "Записи")));
}

impl PeriscopeWindow {
    pub fn new(app: &adw::Application, rt: tokio::runtime::Handle) -> Self {
        let settings = AppSettings::load();
        i18n::init(settings.language);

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
        let devices_view: adw::ToolbarView = dev_builder.object("devices_view").unwrap();
        let deps_ui = DepsUi {
            group: dev_builder.object("deps_group").unwrap(),
            download_all_button: dev_builder.object("deps_download_all_button").unwrap(),
            adb_row: dev_builder.object("dep_adb_row").unwrap(),
            adb_button: dev_builder.object("dep_adb_button").unwrap(),
            server_row: dev_builder.object("dep_server_row").unwrap(),
            server_button: dev_builder.object("dep_server_button").unwrap(),
        };
        deps_ui.group.set_title(tr("Components", "Компоненты"));
        deps_ui
            .download_all_button
            .set_label(tr("Download All", "Скачать всё"));
        deps_ui.adb_button.set_label(tr("Download", "Скачать"));
        deps_ui.server_button.set_label(tr("Download", "Скачать"));
        let presets_box: gtk4::Grid = dev_builder.object("presets_box").unwrap();
        let devices_group: adw::PreferencesGroup = dev_builder.object("devices_group").unwrap();
        let devices_list: gtk4::ListBox = dev_builder.object("devices_list").unwrap();
        let devices_count_label: gtk4::Label = dev_builder.object("devices_count_label").unwrap();
        let empty_group: adw::PreferencesGroup = dev_builder.object("empty_group").unwrap();
        let refresh_button: gtk4::Button = dev_builder.object("refresh_button").unwrap();
        let restart_adb_button: gtk4::Button = dev_builder.object("restart_adb_button").unwrap();
        let guide_wifi_button: gtk4::Button = dev_builder.object("guide_wifi_button").unwrap();
        let guide_refresh_button: gtk4::Button =
            dev_builder.object("guide_refresh_button").unwrap();
        let guide_restart_adb_button: gtk4::Button =
            dev_builder.object("guide_restart_adb_button").unwrap();
        let wireless_button: gtk4::Button = dev_builder.object("wireless_button").unwrap();
        let github_button: gtk4::Button = dev_builder.object("github_button").unwrap();
        let menu_button: gtk4::MenuButton = dev_builder.object("menu_button").unwrap();

        let ses_builder =
            gtk4::Builder::from_resource(&format!("{RESOURCE_PREFIX}/ui/session_view.ui"));
        let session_view: adw::ToolbarView = ses_builder.object("session_view").unwrap();
        let disconnect_button: gtk4::Button = ses_builder.object("disconnect_button").unwrap();
        let session_title_label: gtk4::Label = ses_builder.object("session_title_label").unwrap();
        let stream_badge: gtk4::Label = ses_builder.object("stream_badge").unwrap();
        let fullscreen_button: gtk4::ToggleButton =
            ses_builder.object("fullscreen_button").unwrap();
        let screenshot_button: gtk4::Button = ses_builder.object("screenshot_button").unwrap();
        let mute_button: gtk4::ToggleButton = ses_builder.object("mute_button").unwrap();
        let video_picture: gtk4::Picture = ses_builder.object("video_picture").unwrap();
        let connecting_overlay: gtk4::Box = ses_builder.object("connecting_overlay").unwrap();
        let connecting_label: gtk4::Label = ses_builder.object("connecting_label").unwrap();
        let btn_back: gtk4::Button = ses_builder.object("btn_back").unwrap();
        let btn_home: gtk4::Button = ses_builder.object("btn_home").unwrap();
        let btn_recents: gtk4::Button = ses_builder.object("btn_recents").unwrap();
        let btn_screen_off: gtk4::ToggleButton = ses_builder.object("btn_screen_off").unwrap();
        let btn_rotate: gtk4::Button = ses_builder.object("btn_rotate").unwrap();
        let btn_vol_down: gtk4::Button = ses_builder.object("btn_vol_down").unwrap();
        let btn_vol_up: gtk4::Button = ses_builder.object("btn_vol_up").unwrap();
        let btn_notifications: gtk4::Button = ses_builder.object("btn_notifications").unwrap();
        let btn_clipboard: gtk4::Button = ses_builder.object("btn_clipboard").unwrap();
        let btn_record: gtk4::ToggleButton = ses_builder.object("btn_record").unwrap();
        let rec_timer_label: gtk4::Label = ses_builder.object("rec_timer_label").unwrap();
        let btn_recordings_folder: gtk4::Button =
            ses_builder.object("btn_recordings_folder").unwrap();

        localize_static_ui(&dev_builder, &ses_builder, &menu_button);

        view_stack.add_named(&devices_view, Some("devices"));
        view_stack.add_named(&session_view, Some("session"));
        view_stack.set_visible_child_name("devices");
        window.set_application(Some(app));

        let session_ui = SessionUi {
            toast_overlay: toast_overlay.clone(),
            view_stack: view_stack.clone(),
            session_title_label,
            stream_badge,
            connecting_overlay,
            connecting_label,
            video_picture: video_picture.clone(),
            btn_screen_off: btn_screen_off.clone(),
            mute_button: mute_button.clone(),
            btn_record: btn_record.clone(),
            rec_timer_label: rec_timer_label.clone(),
            deps_ui: deps_ui.clone(),
        };

        let state = Rc::new(RefCell::new(AppState {
            settings,
            rt,
            devices: Vec::new(),
            hw_serials: HashMap::new(),
            battery_levels: HashMap::new(),
            session: None,
            active_serial: None,
            active_is_wireless: false,
            active_codec: None,
            video_pipeline: None,
            audio_pipeline: None,
            recorder: None,
            video_size: (0, 0),
            active_buttons: 0,
            last_cursor: None,
            last_drag_pos: None,
            screen_off: false,
            user_requested_disconnect: false,
            reconnect_attempts: 0,
            preset_buttons: Vec::new(),
            pending_update: None,
            update_ready_target: None,
        }));

        for (idx, preset) in Preset::all().into_iter().enumerate() {
            let content = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
            content.set_hexpand(true);
            content.set_valign(gtk4::Align::Center);

            let icon_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
            icon_box.set_size_request(38, 38);
            icon_box.set_hexpand(false);
            icon_box.set_vexpand(false);
            icon_box.set_halign(gtk4::Align::Start);
            icon_box.set_valign(gtk4::Align::Center);
            icon_box.add_css_class("preset-icon-box");

            let icon = gtk4::Image::from_icon_name(preset.icon_name());
            icon.set_pixel_size(18);
            icon.set_hexpand(true);
            icon.set_vexpand(true);
            icon.set_halign(gtk4::Align::Center);
            icon.set_valign(gtk4::Align::Center);
            icon_box.append(&icon);

            let text_box = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
            text_box.set_hexpand(true);
            text_box.set_valign(gtk4::Align::Center);

            let title = gtk4::Label::new(Some(preset.label()));
            title.set_halign(gtk4::Align::Start);
            title.set_xalign(0.0);
            title.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            title.add_css_class("preset-title");

            let spec = gtk4::Label::new(Some(preset.short_spec()));
            spec.set_halign(gtk4::Align::Start);
            spec.set_xalign(0.0);
            spec.set_ellipsize(gtk4::pango::EllipsizeMode::End);
            spec.add_css_class("preset-spec");

            text_box.append(&title);
            text_box.append(&spec);

            let check = gtk4::Image::from_icon_name("object-select-symbolic");
            check.set_halign(gtk4::Align::End);
            check.set_valign(gtk4::Align::Center);
            check.add_css_class("preset-check");

            content.append(&icon_box);
            content.append(&text_box);
            content.append(&check);

            let btn = gtk4::Button::builder().child(&content).build();
            btn.set_hexpand(true);
            btn.set_halign(gtk4::Align::Fill);
            btn.add_css_class("preset-button");

            let state_clone = state.clone();
            btn.connect_clicked(move |_| {
                let mut st = state_clone.borrow_mut();
                preset.apply(&mut st.settings);
                st.settings.save();
                st.update_preset_styles();
            });

            let col = (idx % 2) as i32;
            let row = (idx / 2) as i32;
            presets_box.attach(&btn, col, row, 1, 1);
            state.borrow_mut().preset_buttons.push((preset, btn));
        }
        state.borrow().update_preset_styles();

        // Shared refresh callback (merges duplicate USB / Wi-Fi entries for the same phone).
        let ui_refresh_slot: RefreshSlot = Rc::new(RefCell::new(None));
        let ui_refresh: RefreshFn = {
            let state = state.clone();
            let window = window.clone();
            let devices_group = devices_group.clone();
            let devices_list = devices_list.clone();
            let devices_count_label = devices_count_label.clone();
            let empty_group = empty_group.clone();
            let toast_overlay = toast_overlay.clone();
            let session_ui = session_ui.clone();
            let slot_weak = Rc::downgrade(&ui_refresh_slot);

            Rc::new(move || {
                let adb_is_ok = deps::check_adb(&state.borrow().settings.adb_path).is_ok();
                if !adb_is_ok {
                    update_deps_banner(&state, &session_ui.deps_ui);
                    return;
                }
                let (adb, rt, known_hw) = {
                    let st = state.borrow();
                    (st.adb(), st.rt.clone(), st.hw_serials.clone())
                };
                let (tx, rx) = async_channel::bounded(1);
                rt.spawn(async move {
                    let res = adb.list_devices().await;
                    let out = match res {
                        Ok(devices) => {
                            let mut batteries = HashMap::new();
                            let mut hw_updates = HashMap::new();
                            for dev in &devices {
                                if dev.state.is_online() {
                                    if let Some(level) = adb.battery_level(&dev.serial).await {
                                        batteries.insert(dev.serial.clone(), level);
                                    }
                                    if !known_hw.contains_key(&dev.serial) {
                                        if let Some(hw) = adb.hardware_serial(&dev.serial).await {
                                            hw_updates.insert(dev.serial.clone(), hw);
                                        }
                                    }
                                }
                            }
                            Ok((devices, batteries, hw_updates))
                        }
                        Err(err) => Err(err),
                    };
                    let _ = tx.send(out).await;
                });

                let state = state.clone();
                let window = window.clone();
                let devices_group = devices_group.clone();
                let devices_list = devices_list.clone();
                let devices_count_label = devices_count_label.clone();
                let empty_group = empty_group.clone();
                let toast_overlay = toast_overlay.clone();
                let session_ui = session_ui.clone();
                let slot_weak = slot_weak.clone();

                glib::spawn_future_local(async move {
                    let Ok(result) = rx.recv().await else {
                        return;
                    };
                    let refresh_cb = slot_weak
                        .upgrade()
                        .and_then(|s| s.borrow().clone())
                        .unwrap_or_else(|| Rc::new(|| {}));

                    match result {
                        Ok((devices, batteries, hw_updates)) => {
                            let groups = {
                                let mut st = state.borrow_mut();
                                st.devices = devices.clone();
                                st.battery_levels = batteries;
                                for (k, v) in hw_updates {
                                    st.hw_serials.insert(k, v);
                                }
                                group_devices(&devices, &st.hw_serials)
                            };
                            clear_list_box(&devices_list);

                            for group in &groups {
                                let battery = {
                                    let st = state.borrow();
                                    group
                                        .usb
                                        .as_ref()
                                        .and_then(|d| st.battery_levels.get(&d.serial).copied())
                                        .or_else(|| {
                                            group.wifi.as_ref().and_then(|d| {
                                                st.battery_levels.get(&d.serial).copied()
                                            })
                                        })
                                };
                                let row = build_device_group_row(
                                    group,
                                    battery,
                                    &window,
                                    state.clone(),
                                    session_ui.clone(),
                                    refresh_cb.clone(),
                                );
                                devices_list.append(&row);
                            }

                            let count = groups.len();
                            devices_group.set_visible(count > 0);
                            empty_group.set_visible(count == 0);
                            devices_count_label.set_label(&device_count_label(count));
                        }
                        Err(err) => {
                            let err_str = err.to_string();
                            state.borrow_mut().devices.clear();
                            devices_group.set_visible(false);
                            empty_group.set_visible(true);
                            devices_count_label.set_label("");
                            if deps::looks_like_adb_failure(&err_str) {
                                update_deps_banner(&state, &session_ui.deps_ui);
                                show_adb_error_toast(
                                    &toast_overlay,
                                    &format!("ADB: {err_str}"),
                                    state.clone(),
                                    session_ui.deps_ui.clone(),
                                    Some(refresh_cb),
                                );
                            } else {
                                show_toast(&toast_overlay, &format!("ADB: {err_str}"));
                            }
                        }
                    }
                });
            })
        };
        *ui_refresh_slot.borrow_mut() = Some(ui_refresh.clone());

        update_deps_banner(&state, &deps_ui);
        {
            let state_c = state.clone();
            let deps_c = deps_ui.clone();
            let toast_c = toast_overlay.clone();
            let refresh_c = ui_refresh.clone();
            deps_ui.adb_button.connect_clicked(move |btn| {
                download_adb_action(
                    btn.clone(),
                    state_c.clone(),
                    deps_c.clone(),
                    toast_c.clone(),
                    None,
                    Some(refresh_c.clone()),
                    None,
                );
            });
        }
        {
            let state_c = state.clone();
            let deps_c = deps_ui.clone();
            let toast_c = toast_overlay.clone();
            deps_ui.server_button.connect_clicked(move |btn| {
                download_server_action(
                    btn.clone(),
                    state_c.clone(),
                    deps_c.clone(),
                    toast_c.clone(),
                    None,
                    None,
                );
            });
        }
        {
            let state_c = state.clone();
            let deps_c = deps_ui.clone();
            let toast_c = toast_overlay.clone();
            let refresh_c = ui_refresh.clone();
            deps_ui.download_all_button.connect_clicked(move |btn| {
                download_all_missing_action(
                    btn.clone(),
                    state_c.clone(),
                    deps_c.clone(),
                    toast_c.clone(),
                    refresh_c.clone(),
                );
            });
        }

        ui_refresh();
        {
            let ui_refresh = ui_refresh.clone();
            let view_stack = view_stack.clone();
            glib::timeout_add_local(Duration::from_secs(4), move || {
                if view_stack.visible_child_name().as_deref() == Some("devices") {
                    ui_refresh();
                }
                glib::ControlFlow::Continue
            });
        }

        for btn in [&refresh_button, &guide_refresh_button] {
            let ui_refresh = ui_refresh.clone();
            btn.connect_clicked(move |_| ui_refresh());
        }

        for btn in [&restart_adb_button, &guide_restart_adb_button] {
            let state = state.clone();
            let toast_overlay = toast_overlay.clone();
            let ui_refresh = ui_refresh.clone();
            let deps_ui = deps_ui.clone();
            btn.connect_clicked(move |button| {
                button.set_sensitive(false);
                let (adb, rt) = {
                    let st = state.borrow();
                    (st.adb(), st.rt.clone())
                };
                let (tx, rx) = async_channel::bounded(1);
                rt.spawn(async move {
                    let res = adb.restart_server().await;
                    let _ = tx.send(res).await;
                });
                let button = button.clone();
                let toast_overlay = toast_overlay.clone();
                let ui_refresh = ui_refresh.clone();
                let state = state.clone();
                let deps_ui = deps_ui.clone();
                glib::spawn_future_local(async move {
                    button.set_sensitive(true);
                    match rx.recv().await {
                        Ok(Ok(())) => {
                            show_toast(&toast_overlay, tr("ADB restarted", "ADB перезапущен"));
                            ui_refresh();
                        }
                        Ok(Err(err)) => {
                            let err_str = err.to_string();
                            if deps::looks_like_adb_failure(&err_str) {
                                update_deps_banner(&state, &deps_ui);
                                show_adb_error_toast(
                                    &toast_overlay,
                                    &format!("ADB: {err_str}"),
                                    state.clone(),
                                    deps_ui.clone(),
                                    Some(ui_refresh.clone()),
                                );
                            } else {
                                show_toast(&toast_overlay, &format!("ADB: {err_str}"));
                            }
                        }
                        Err(_) => {}
                    }
                });
            });
        }

        {
            let window = window.clone();
            github_button.connect_clicked(move |_| {
                let launcher = gtk4::UriLauncher::new("https://github.com/thedreamty/periscope");
                launcher.launch(Some(&window), gio::Cancellable::NONE, |_| {});
            });
        }

        {
            let window = window.clone();
            btn_recordings_folder.connect_clicked(move |_| {
                open_recordings_folder(&window);
            });
        }

        for btn in [&wireless_button, &guide_wifi_button] {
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
                    None,
                );
            });
        }

        // Live recording timer updated while recorder is active.
        {
            let state = state.clone();
            let rec_timer_label = rec_timer_label.clone();
            glib::timeout_add_local(Duration::from_millis(500), move || {
                let elapsed = state
                    .borrow()
                    .recorder
                    .as_ref()
                    .map(|(rec, _)| rec.elapsed_secs());
                if let Some(secs) = elapsed {
                    rec_timer_label.set_label(&format!("{:02}:{:02}", secs / 60, secs % 60));
                    rec_timer_label.set_visible(true);
                } else if rec_timer_label.is_visible() {
                    rec_timer_label.set_visible(false);
                }
                glib::ControlFlow::Continue
            });
        }

        {
            let state = state.clone();
            let view_stack = view_stack.clone();
            let video_picture = video_picture.clone();
            let btn_record = btn_record.clone();
            let toast_overlay = toast_overlay.clone();
            let window = window.clone();
            let fullscreen_button = fullscreen_button.clone();
            disconnect_button.connect_clicked(move |_| {
                state.borrow_mut().user_requested_disconnect = true;
                stop_active_session(&state, &video_picture, &btn_record, Some(&toast_overlay));
                if fullscreen_button.is_active() {
                    fullscreen_button.set_active(false);
                    window.unfullscreen();
                }
                view_stack.set_visible_child_name("devices");
            });
        }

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

        // Record screen toggle (video + Opus audio, MP4/MKV from Preferences -> Video).
        {
            let state = state.clone();
            let toast_overlay = toast_overlay.clone();
            let rec_timer_label = rec_timer_label.clone();
            let window = window.clone();
            btn_record.connect_toggled(move |btn| {
                if btn.is_active() {
                    let (codec, format, initial_cfg, audio_cfg) = {
                        let st = state.borrow();
                        let Some(codec) = st.active_codec else {
                            btn.set_active(false);
                            return;
                        };
                        let v_cfg = st
                            .video_pipeline
                            .as_ref()
                            .and_then(|vp| vp.last_config().map(|c| c.to_vec()));
                        let a_cfg = st
                            .audio_pipeline
                            .as_ref()
                            .and_then(|ap| ap.last_config().map(|c| c.to_vec()));
                        (codec, st.settings.record_format, v_cfg, a_cfg)
                    };
                    let path = match recording_output_path(format) {
                        Ok(p) => p,
                        Err(err) => {
                            show_toast(&toast_overlay, &err.to_string());
                            btn.set_active(false);
                            return;
                        }
                    };
                    match RecorderPipeline::new(
                        codec,
                        format,
                        &path,
                        initial_cfg.as_deref(),
                        audio_cfg.as_deref(),
                    ) {
                        Ok(rec) => {
                            btn.add_css_class("recording-active");
                            rec_timer_label.set_label("00:00");
                            rec_timer_label.set_visible(true);
                            let mut st = state.borrow_mut();
                            st.recorder = Some((rec, path));
                            st.send_control(ControlMessage::ResetVideo);
                        }
                        Err(err) => {
                            show_toast(&toast_overlay, &err.to_string());
                            btn.set_active(false);
                        }
                    }
                } else {
                    btn.remove_css_class("recording-active");
                    rec_timer_label.set_visible(false);
                    if let Some((rec, path)) = state.borrow_mut().recorder.take() {
                        if rec.finish() {
                            let toast = adw::Toast::builder()
                                .title(path.file_name().unwrap_or_default().to_string_lossy())
                                .button_label(tr("Open", "Открыть"))
                                .timeout(6)
                                .build();
                            let window = window.clone();
                            toast.connect_button_clicked(move |_| open_recordings_folder(&window));
                            toast_overlay.add_toast(toast);
                        } else {
                            let _ = std::fs::remove_file(&path);
                            show_toast(
                                &toast_overlay,
                                tr("No frames captured", "Кадры не получены"),
                            );
                        }
                    }
                }
            });
        }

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
                                &path.file_name().unwrap_or_default().to_string_lossy(),
                            ),
                            Err(err) => show_toast(&toast_overlay, &err.to_string()),
                        },
                        Err(err) => show_toast(&toast_overlay, &err.to_string()),
                    }
                });
            });
        }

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
            btn_clipboard.connect_clicked(move |_| {
                st.borrow().send_control(ControlMessage::GetClipboard {
                    copy_key: CopyKey::Copy,
                });
            });
        }

        attach_input_controllers(&video_picture, state.clone(), fullscreen_button.clone());
        attach_drop_target(
            &video_picture,
            state.clone(),
            session_ui.toast_overlay.clone(),
        );

        let recordings_action = gio::ActionEntry::builder("open-recordings")
            .activate({
                let window = window.clone();
                move |_, _, _| open_recordings_folder(&window)
            })
            .build();
        let prefs_action = gio::ActionEntry::builder("preferences")
            .activate({
                let window = window.clone();
                let state = state.clone();
                let deps_ui = deps_ui.clone();
                let toast_overlay = session_ui.toast_overlay.clone();
                let ui_refresh = ui_refresh.clone();
                move |_, _, _| {
                    open_preferences_dialog(
                        &window,
                        state.clone(),
                        deps_ui.clone(),
                        toast_overlay.clone(),
                        ui_refresh.clone(),
                        None,
                    )
                }
            })
            .build();
        let update_action = gio::ActionEntry::builder("check-updates")
            .activate({
                let window = window.clone();
                let state = state.clone();
                let toast_overlay = session_ui.toast_overlay.clone();
                move |_, _, _| {
                    trigger_update_check(state.clone(), &window, &toast_overlay, None, None, true);
                }
            })
            .build();
        let about_action = gio::ActionEntry::builder("about")
            .activate({
                let window = window.clone();
                move |_, _, _| show_about_dialog(&window)
            })
            .build();
        window.add_action_entries([recordings_action, prefs_action, update_action, about_action]);

        tray::refresh_if_installed();
        trigger_update_check(
            state.clone(),
            &window,
            &session_ui.toast_overlay,
            None,
            None,
            false,
        );

        {
            let state = state.clone();
            let video_picture = video_picture.clone();
            let btn_record = btn_record.clone();
            window.connect_close_request(move |_| {
                stop_active_session(&state, &video_picture, &btn_record, None);
                glib::Propagation::Proceed
            });
        }

        Self {
            window,
            state,
            session_ui,
        }
    }

    pub fn present(&self) {
        self.window.present();
    }

    pub fn connect_request(&self, req: ConnectRequest) {
        let target = {
            let st = self.state.borrow();
            match req {
                ConnectRequest::Serial(serial) => {
                    let known = st
                        .settings
                        .recent_devices
                        .iter()
                        .find(|d| d.serial == serial);
                    let name = known
                        .map(|d| d.name.clone())
                        .unwrap_or_else(|| serial.clone());
                    let is_wireless = known
                        .map(|d| d.is_wireless)
                        .unwrap_or_else(|| serial.contains(':') || serial.contains("_adb-tls"));
                    Some((serial, name, is_wireless))
                }
                ConnectRequest::Last => st
                    .settings
                    .recent_devices
                    .first()
                    .map(|d| (d.serial.clone(), d.name.clone(), d.is_wireless))
                    .or_else(|| {
                        st.devices
                            .iter()
                            .find(|d| d.state.is_online())
                            .map(|d| (d.serial.clone(), d.display_name(), d.is_wireless))
                    }),
            }
        };

        let Some((serial, display_name, is_wireless)) = target else {
            show_toast(
                &self.session_ui.toast_overlay,
                tr("No recent device", "Нет недавнего устройства"),
            );
            return;
        };

        if !is_wireless {
            launch_session(
                serial,
                display_name,
                false,
                self.state.clone(),
                self.session_ui.clone(),
            );
            return;
        }

        let (adb, rt) = {
            let mut st = self.state.borrow_mut();
            if let Some(resolved) = deps::check_adb(&st.settings.adb_path).resolved_path() {
                if st.settings.adb_path != resolved {
                    st.settings.adb_path = resolved.to_string();
                    st.settings.save();
                }
            }
            (st.adb(), st.rt.clone())
        };
        let (tx, rx) = async_channel::bounded(1);
        let serial_bg = serial.clone();
        rt.spawn(async move {
            let already_online = adb
                .list_devices()
                .await
                .map(|devs| {
                    devs.iter()
                        .any(|d| d.serial == serial_bg && d.state.is_online())
                })
                .unwrap_or(false);
            let res = if !already_online && serial_bg.contains(':') {
                adb.connect(&serial_bg)
                    .await
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            } else {
                Ok(())
            };
            let _ = tx.send(res).await;
        });

        let state = self.state.clone();
        let ui = self.session_ui.clone();
        glib::spawn_future_local(async move {
            match rx.recv().await {
                Ok(Ok(())) => {
                    launch_session(serial, display_name, true, state, ui);
                }
                Ok(Err(err)) => {
                    if deps::looks_like_adb_failure(&err) {
                        update_deps_banner(&state, &ui.deps_ui);
                        show_adb_error_toast(
                            &ui.toast_overlay,
                            &format!("ADB: {err}"),
                            state.clone(),
                            ui.deps_ui.clone(),
                            None,
                        );
                    } else {
                        show_toast(&ui.toast_overlay, &err);
                    }
                }
                Err(_) => {}
            }
        });
    }
}

fn attach_drop_target(
    video_picture: &gtk4::Picture,
    state: Rc<RefCell<AppState>>,
    toast_overlay: adw::ToastOverlay,
) {
    let drop_target = gtk4::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    drop_target.connect_drop(move |_target, value, _x, _y| {
        let Ok(file_list) = value.get::<gdk::FileList>() else {
            return false;
        };
        let Some(serial) = state.borrow().active_serial.clone() else {
            return false;
        };
        let (adb, rt) = {
            let st = state.borrow();
            (st.adb(), st.rt.clone())
        };

        for file in file_list.files() {
            let Some(path) = file.path() else {
                continue;
            };
            let is_apk = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("apk"));
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();

            if is_apk {
                show_toast(&toast_overlay, &format!("APK: {name}…"));
            }

            let adb = adb.clone();
            let serial = serial.clone();
            let (tx, rx) = async_channel::bounded(1);
            rt.spawn(async move {
                let res = if is_apk {
                    adb.install_apk(&serial, &path).await
                } else {
                    adb.push(&serial, &path, "/sdcard/Download/").await
                };
                let _ = tx.send(res).await;
            });

            let toast_overlay = toast_overlay.clone();
            glib::spawn_future_local(async move {
                match rx.recv().await {
                    Ok(Ok(())) => {
                        let msg = if is_apk {
                            format!("{}: {name}", tr("Installed", "Установлено"))
                        } else {
                            format!("{}: {name}", tr("Sent", "Отправлено"))
                        };
                        show_toast(&toast_overlay, &msg);
                    }
                    Ok(Err(err)) => show_toast(&toast_overlay, &err.to_string()),
                    Err(_) => {}
                }
            });
        }
        true
    });
    video_picture.add_controller(drop_target);
}

#[allow(clippy::too_many_arguments)]
fn run_tcpip_and_connect(
    btn: gtk4::Button,
    state: Rc<RefCell<AppState>>,
    serial: String,
    port: u16,
    ip: String,
    toast_overlay: adw::ToastOverlay,
    ui_refresh: RefreshFn,
    dialog_to_close: Option<adw::Dialog>,
) {
    btn.set_sensitive(false);
    let (adb, rt) = {
        let st = state.borrow();
        (st.adb(), st.rt.clone())
    };

    let (tx, rx) = async_channel::bounded(1);
    rt.spawn(async move {
        if let Err(err) = adb.enable_tcpip(&serial, port).await {
            let _ = tx.send(Err(format!("adb tcpip: {err}"))).await;
            return;
        }
        tokio::time::sleep(Duration::from_millis(1500)).await;

        let target_ip = if ip.is_empty() {
            adb.device_ip(&serial).await.unwrap_or_default()
        } else {
            ip
        };

        if target_ip.is_empty() {
            let msg = if i18n::is_ru() {
                format!("Порт {port} открыт")
            } else {
                format!("Port {port} opened")
            };
            let _ = tx.send(Ok((false, msg))).await;
            return;
        }

        let addr = format!("{target_ip}:{port}");
        let first_try = adb.connect(&addr).await;
        let final_try = match first_try {
            Ok(msg) => Ok(msg),
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(900)).await;
                adb.connect(&addr).await
            }
        };
        match final_try {
            Ok(_) => {
                let _ = tx.send(Ok((true, addr))).await;
            }
            Err(err) => {
                let _ = tx.send(Err(err.to_string())).await;
            }
        }
    });

    glib::spawn_future_local(async move {
        btn.set_sensitive(true);
        let Ok(res) = rx.recv().await else {
            return;
        };
        match res {
            Ok((connected, msg)) => {
                show_toast(&toast_overlay, &msg);
                ui_refresh();
                if connected {
                    if let Some(d) = dialog_to_close {
                        d.close();
                    }
                }
            }
            Err(err) => show_toast(&toast_overlay, &err),
        }
    });
}

fn clear_list_box(list: &gtk4::ListBox) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
}

fn apply_status_badge(badge: &gtk4::Label, state: &DeviceState) {
    badge.set_label(device_state_label(state));
    badge.remove_css_class("device-status-online");
    badge.remove_css_class("device-status-warning");
    badge.remove_css_class("device-status-offline");
    match state {
        DeviceState::Online => badge.add_css_class("device-status-online"),
        DeviceState::Unauthorized | DeviceState::NoPermissions => {
            badge.add_css_class("device-status-warning")
        }
        _ => badge.add_css_class("device-status-offline"),
    }
}

fn build_device_group_row(
    group: &DeviceGroup,
    battery: Option<u8>,
    window: &adw::ApplicationWindow,
    state: Rc<RefCell<AppState>>,
    ui: SessionUi,
    ui_refresh: Rc<dyn Fn()>,
) -> adw::ActionRow {
    let preferred = group.preferred().expect("DeviceGroup always has a device");
    let selected_wireless: Rc<Cell<bool>> = Rc::new(Cell::new(preferred.is_wireless));

    let icon_name = if preferred.is_wireless {
        "network-wireless-symbolic"
    } else {
        "phone-symbolic"
    };
    let row_icon = gtk4::Image::from_icon_name(icon_name);

    let row = adw::ActionRow::builder()
        .title(&group.display_name)
        .subtitle(&preferred.serial)
        .build();
    row.add_prefix(&row_icon);

    if let Some(level) = battery {
        let bat = gtk4::Label::new(Some(&format!("{level}%")));
        bat.set_valign(gtk4::Align::Center);
        bat.add_css_class("battery-badge");
        row.add_suffix(&bat);
    }

    let badge = gtk4::Label::new(None);
    badge.set_valign(gtk4::Align::Center);
    badge.add_css_class("device-status-badge");
    apply_status_badge(&badge, &preferred.state);

    let mirror_btn = gtk4::Button::builder()
        .label(tr("Mirror", "Открыть"))
        .valign(gtk4::Align::Center)
        .sensitive(preferred.state.is_online())
        .build();
    mirror_btn.add_css_class("suggested-action");
    mirror_btn.add_css_class("pill");

    // If both USB and Wi-Fi exist for this phone, show a clean linked transport switcher.
    if let (Some(usb_dev), Some(wifi_dev)) = (&group.usb, &group.wifi) {
        let switcher = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        switcher.set_valign(gtk4::Align::Center);
        switcher.add_css_class("linked");

        let usb_btn = gtk4::ToggleButton::with_label("USB");
        usb_btn.add_css_class("transport-toggle");
        let wifi_btn = gtk4::ToggleButton::with_label("Wi-Fi");
        wifi_btn.add_css_class("transport-toggle");
        wifi_btn.set_group(Some(&usb_btn));

        if preferred.is_wireless {
            wifi_btn.set_active(true);
        } else {
            usb_btn.set_active(true);
        }

        let sync_row = {
            let row = row.clone();
            let row_icon = row_icon.clone();
            let badge = badge.clone();
            let mirror_btn = mirror_btn.clone();
            let selected_wireless = selected_wireless.clone();
            let usb_dev = usb_dev.clone();
            let wifi_dev = wifi_dev.clone();
            Rc::new(move |use_wifi: bool| {
                selected_wireless.set(use_wifi);
                let active = if use_wifi { &wifi_dev } else { &usb_dev };
                row.set_subtitle(&active.serial);
                row_icon.set_icon_name(Some(if use_wifi {
                    "network-wireless-symbolic"
                } else {
                    "phone-symbolic"
                }));
                apply_status_badge(&badge, &active.state);
                mirror_btn.set_sensitive(active.state.is_online());
            })
        };

        {
            let sync = sync_row.clone();
            usb_btn.connect_toggled(move |b| {
                if b.is_active() {
                    sync(false);
                }
            });
        }
        {
            let sync = sync_row.clone();
            wifi_btn.connect_toggled(move |b| {
                if b.is_active() {
                    sync(true);
                }
            });
        }

        switcher.append(&usb_btn);
        switcher.append(&wifi_btn);
        row.add_suffix(&switcher);
    } else {
        let transport_badge = gtk4::Label::new(Some(if preferred.is_wireless {
            "Wi-Fi"
        } else {
            "USB"
        }));
        transport_badge.set_valign(gtk4::Align::Center);
        transport_badge.add_css_class("device-transport-badge");
        row.add_suffix(&transport_badge);
    }

    row.add_suffix(&badge);

    // Quick action: disconnect Wi-Fi if present, or offer USB → Wi-Fi setup if USB-only.
    if let Some(wifi_dev) = &group.wifi {
        let disconnect_btn = gtk4::Button::builder()
            .icon_name("network-offline-symbolic")
            .tooltip_text(tr("Disconnect Wi-Fi", "Отключить Wi-Fi"))
            .valign(gtk4::Align::Center)
            .build();
        disconnect_btn.add_css_class("flat");
        disconnect_btn.add_css_class("circular");

        let serial = wifi_dev.serial.clone();
        let state = state.clone();
        let toast_overlay = ui.toast_overlay.clone();
        let ui_refresh = ui_refresh.clone();
        disconnect_btn.connect_clicked(move |_| {
            let (adb, rt) = {
                let st = state.borrow();
                (st.adb(), st.rt.clone())
            };
            let serial_bg = serial.clone();
            let (tx, rx) = async_channel::bounded(1);
            rt.spawn(async move {
                // Resolve the real ip:port before disconnecting mDNS TLS devices so
                // the user can reconnect instantly without waiting for a new mDNS cycle.
                let reconnect_addr = if serial_bg.contains("_adb-tls-connect") {
                    let prefix = serial_bg
                        .split("._adb-tls-connect")
                        .next()
                        .unwrap_or(&serial_bg);
                    adb.mdns_services().await.ok().and_then(|services| {
                        services
                            .into_iter()
                            .find(|s| {
                                s.service_type.contains("_adb-tls-connect") && s.name == prefix
                            })
                            .map(|s| s.address)
                    })
                } else if serial_bg.contains(':') {
                    Some(serial_bg.clone())
                } else {
                    None
                };

                let res = adb.disconnect(&serial_bg).await.map(|()| reconnect_addr);
                let _ = tx.send(res).await;
            });
            let state = state.clone();
            let toast_overlay = toast_overlay.clone();
            let ui_refresh = ui_refresh.clone();
            glib::spawn_future_local(async move {
                match rx.recv().await {
                    Ok(Ok(Some(addr))) => {
                        ui_refresh();
                        let toast = adw::Toast::builder()
                            .title(tr("Wi-Fi disconnected", "Wi-Fi отключён"))
                            .button_label(tr("Reconnect", "Подключить"))
                            .timeout(8)
                            .build();
                        let overlay_c = toast_overlay.clone();
                        toast.connect_button_clicked(move |_| {
                            let (adb, rt) = {
                                let st = state.borrow();
                                (st.adb(), st.rt.clone())
                            };
                            let addr_bg = addr.clone();
                            let (tx2, rx2) = async_channel::bounded(1);
                            rt.spawn(async move {
                                let res = adb.connect(&addr_bg).await;
                                let _ = tx2.send(res).await;
                            });
                            let overlay_c2 = overlay_c.clone();
                            let refresh_c2 = ui_refresh.clone();
                            glib::spawn_future_local(async move {
                                match rx2.recv().await {
                                    Ok(Ok(msg)) => {
                                        show_toast(&overlay_c2, &msg);
                                        refresh_c2();
                                    }
                                    Ok(Err(err)) => show_toast(&overlay_c2, &err.to_string()),
                                    Err(_) => {}
                                }
                            });
                        });
                        toast_overlay.add_toast(toast);
                    }
                    Ok(Ok(None)) => {
                        ui_refresh();
                        show_toast(&toast_overlay, tr("Wi-Fi disconnected", "Wi-Fi отключён"));
                    }
                    Ok(Err(err)) => show_toast(&toast_overlay, &err.to_string()),
                    Err(_) => {}
                }
            });
        });
        row.add_suffix(&disconnect_btn);
    } else if let Some(usb_dev) = &group.usb {
        if usb_dev.state.is_online() {
            let tcpip_btn = gtk4::Button::builder()
                .icon_name("network-wireless-symbolic")
                .tooltip_text(tr("Enable Wi-Fi", "Включить Wi-Fi"))
                .valign(gtk4::Align::Center)
                .build();
            tcpip_btn.add_css_class("flat");
            tcpip_btn.add_css_class("circular");

            let serial = usb_dev.serial.clone();
            let window = window.clone();
            let state = state.clone();
            let toast_overlay = ui.toast_overlay.clone();
            let ui_refresh = ui_refresh.clone();
            tcpip_btn.connect_clicked(move |_| {
                open_wireless_dialog(
                    &window,
                    state.clone(),
                    toast_overlay.clone(),
                    ui_refresh.clone(),
                    Some(serial.clone()),
                );
            });
            row.add_suffix(&tcpip_btn);
        }
    }

    let profile_key = group.key.clone();
    let has_custom_profile = {
        let st = state.borrow();
        st.settings.device_profiles.contains_key(&profile_key)
            || group
                .usb
                .as_ref()
                .is_some_and(|d| st.settings.device_profiles.contains_key(&d.serial))
            || group
                .wifi
                .as_ref()
                .is_some_and(|d| st.settings.device_profiles.contains_key(&d.serial))
    };
    let prefs_btn = gtk4::Button::builder()
        .icon_name("preferences-system-symbolic")
        .tooltip_text(if has_custom_profile {
            tr("Custom settings", "Свои настройки")
        } else {
            tr("Settings", "Настройки")
        })
        .valign(gtk4::Align::Center)
        .build();
    prefs_btn.add_css_class("flat");
    prefs_btn.add_css_class("circular");
    if has_custom_profile {
        prefs_btn.add_css_class("custom-profile-btn");
    }
    {
        let window = window.clone();
        let state = state.clone();
        let deps_ui = ui.deps_ui.clone();
        let toast_overlay = ui.toast_overlay.clone();
        let ui_refresh = ui_refresh.clone();
        prefs_btn.connect_clicked(move |_| {
            open_preferences_dialog(
                &window,
                state.clone(),
                deps_ui.clone(),
                toast_overlay.clone(),
                ui_refresh.clone(),
                Some(profile_key.clone()),
            );
        });
    }
    row.add_suffix(&prefs_btn);

    let usb_serial = group.usb.as_ref().map(|d| d.serial.clone());
    let wifi_serial = group.wifi.as_ref().map(|d| d.serial.clone());
    let display_name = group.display_name.clone();
    mirror_btn.connect_clicked(move |_| {
        let use_wifi = selected_wireless.get();
        let chosen = if use_wifi {
            wifi_serial.clone().or_else(|| usb_serial.clone())
        } else {
            usb_serial.clone().or_else(|| wifi_serial.clone())
        };
        if let Some(serial) = chosen {
            let is_w = wifi_serial.as_deref() == Some(serial.as_str()) && use_wifi;
            launch_session(
                serial,
                display_name.clone(),
                is_w,
                state.clone(),
                ui.clone(),
            );
        }
    });
    row.add_suffix(&mirror_btn);
    row.set_activatable_widget(Some(&mirror_btn));

    row
}

fn launch_session(
    serial: String,
    display_name: String,
    is_wireless: bool,
    state: Rc<RefCell<AppState>>,
    ui: SessionUi,
) {
    stop_active_session(&state, &ui.video_picture, &ui.btn_record, None);

    let report = {
        let mut st = state.borrow_mut();
        let r = deps::check_all(&st.settings.adb_path, &st.settings.scrcpy_server_path);
        let mut changed = false;
        if let Some(resolved) = r.adb.resolved_path() {
            if st.settings.adb_path != resolved {
                st.settings.adb_path = resolved.to_string();
                changed = true;
            }
        }
        if let Some(resolved) = r.scrcpy_server.resolved_path() {
            if st.settings.scrcpy_server_path != resolved {
                st.settings.scrcpy_server_path = resolved.to_string();
                changed = true;
            }
        }
        if changed {
            st.settings.save();
        }
        r
    };

    if !report.all_ok() {
        update_deps_banner(&state, &ui.deps_ui);
        let msg = if !report.adb.is_ok() && !report.scrcpy_server.is_ok() {
            tr(
                "Download adb and scrcpy-server first",
                "Сначала скачайте adb и scrcpy-server",
            )
        } else if !report.adb.is_ok() {
            tr("Download adb first", "Сначала скачайте adb")
        } else {
            tr(
                "Download scrcpy-server first",
                "Сначала скачайте scrcpy-server",
            )
        };
        ui.connecting_overlay.set_visible(false);
        ui.view_stack.set_visible_child_name("devices");
        show_toast(&ui.toast_overlay, msg);
        return;
    }

    let (adb, rt, server_jar, options, turn_screen_off, hw_serial) = {
        let st = state.borrow();
        let hw = st.hw_serial_for(&serial);
        let profile = hw
            .as_deref()
            .filter(|k| st.settings.device_profiles.contains_key(*k))
            .map(|k| st.settings.effective_profile(k))
            .unwrap_or_else(|| st.settings.effective_profile(&serial));
        (
            st.adb(),
            st.rt.clone(),
            st.settings.scrcpy_server_path.clone(),
            profile.to_server_options(),
            profile.turn_screen_off,
            hw,
        )
    };

    ui.session_title_label.set_label(&display_name);
    ui.stream_badge.set_label("…");
    ui.connecting_label
        .set_label(tr("Connecting…", "Подключение…"));
    ui.connecting_overlay.set_visible(true);
    ui.btn_screen_off
        .set_active(turn_screen_off && options.control);
    ui.view_stack.set_visible_child_name("session");
    ui.video_picture.grab_focus();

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
        st.active_serial = Some(serial.clone());
        st.active_is_wireless = is_wireless;
        st.video_size = (0, 0);
        st.screen_off = turn_screen_off;
        st.user_requested_disconnect = false;
    }

    let reconnect_serial = serial;
    let reconnect_name = display_name;

    glib::spawn_future_local(async move {
        while let Ok(event) = event_rx.recv().await {
            match event {
                SessionEvent::Status(msg) => {
                    ui.connecting_label.set_label(&msg);
                }
                SessionEvent::Connected {
                    device_name,
                    video_codec,
                    audio_enabled,
                } => {
                    let final_name = if !device_name.is_empty() {
                        device_name.clone()
                    } else {
                        reconnect_name.clone()
                    };
                    {
                        let mut st = state.borrow_mut();
                        st.reconnect_attempts = 0;
                        st.settings.record_recent_device(
                            &reconnect_serial,
                            &final_name,
                            is_wireless,
                            hw_serial.as_deref(),
                        );
                        st.settings.save();
                    }
                    if !device_name.is_empty() {
                        ui.session_title_label.set_label(&device_name);
                    }
                    let transport = state.borrow().transport_label();
                    ui.stream_badge
                        .set_label(&format!("{} · {transport}", video_codec.display_name()));
                    match VideoPipeline::new(video_codec) {
                        Ok(vp) => {
                            ui.video_picture.set_paintable(Some(&vp.paintable()));
                            state.borrow_mut().video_pipeline = Some(vp);
                            state.borrow_mut().active_codec = Some(video_codec);
                        }
                        Err(err) => {
                            show_toast(&ui.toast_overlay, &err.to_string());
                        }
                    }

                    if audio_enabled {
                        match AudioPipeline::new(AudioCodec::Opus) {
                            Ok(ap) => {
                                ap.set_muted(ui.mute_button.is_active());
                                state.borrow_mut().audio_pipeline = Some(ap);
                            }
                            Err(err) => {
                                show_toast(&ui.toast_overlay, &err.to_string());
                            }
                        }
                    }
                    ui.connecting_overlay.set_visible(false);
                }
                SessionEvent::VideoSize { width, height } => {
                    let mut st = state.borrow_mut();
                    st.video_size = (width, height);
                    let codec_label = st
                        .active_codec
                        .map(|c| c.display_name())
                        .unwrap_or("Stream");
                    let transport = st.transport_label();
                    ui.stream_badge
                        .set_label(&format!("{width}×{height} · {codec_label} · {transport}"));
                }
                SessionEvent::VideoPacket {
                    data,
                    config,
                    key_frame,
                } => {
                    let mut st = state.borrow_mut();
                    if let Some((rec, _)) = &mut st.recorder {
                        rec.push_packet(&data, config, key_frame);
                    }
                    if let Some(vp) = &mut st.video_pipeline {
                        vp.push_packet(data, config, key_frame);
                    }
                }
                SessionEvent::AudioPacket { data, config } => {
                    let mut st = state.borrow_mut();
                    if let Some((rec, _)) = &mut st.recorder {
                        rec.push_audio(&data, config);
                    }
                    if let Some(ap) = &mut st.audio_pipeline {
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
                    if deps::looks_like_adb_failure(&err) {
                        update_deps_banner(&state, &ui.deps_ui);
                        show_adb_error_toast(
                            &ui.toast_overlay,
                            &err,
                            state.clone(),
                            ui.deps_ui.clone(),
                            None,
                        );
                    } else {
                        show_toast(&ui.toast_overlay, &err);
                    }
                }
                SessionEvent::Closed => {
                    let should_reconnect = {
                        let mut st = state.borrow_mut();
                        if is_wireless && !st.user_requested_disconnect && st.reconnect_attempts < 3
                        {
                            st.reconnect_attempts += 1;
                            Some((st.adb(), st.rt.clone(), st.reconnect_attempts))
                        } else {
                            st.reconnect_attempts = 0;
                            None
                        }
                    };

                    stop_active_session(
                        &state,
                        &ui.video_picture,
                        &ui.btn_record,
                        Some(&ui.toast_overlay),
                    );
                    ui.rec_timer_label.set_visible(false);

                    if let Some((adb, rt, attempt)) = should_reconnect {
                        ui.connecting_label.set_label(&format!(
                            "{} ({attempt}/3)",
                            tr("Reconnecting…", "Переподключение…")
                        ));
                        ui.connecting_overlay.set_visible(true);
                        let serial_bg = reconnect_serial.clone();
                        let (tx, rx) = async_channel::bounded(1);
                        rt.spawn(async move {
                            tokio::time::sleep(Duration::from_secs(2)).await;
                            if serial_bg.contains(':') {
                                let _ = adb.connect(&serial_bg).await;
                            }
                            let _ = tx.send(()).await;
                        });
                        let state_rc = state.clone();
                        let ui_rc = ui.clone();
                        let serial_rc = reconnect_serial.clone();
                        let name_rc = reconnect_name.clone();
                        glib::spawn_future_local(async move {
                            if rx.recv().await.is_ok()
                                && !state_rc.borrow().user_requested_disconnect
                            {
                                launch_session(serial_rc, name_rc, true, state_rc, ui_rc);
                            }
                        });
                    } else {
                        ui.connecting_overlay.set_visible(false);
                        ui.view_stack.set_visible_child_name("devices");
                    }
                    break;
                }
            }
        }
    });
}

fn stop_active_session(
    state: &Rc<RefCell<AppState>>,
    video_picture: &gtk4::Picture,
    btn_record: &gtk4::ToggleButton,
    toast_overlay: Option<&adw::ToastOverlay>,
) {
    let finished_recording = {
        let mut st = state.borrow_mut();
        let rec = st.recorder.take();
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
        st.active_is_wireless = false;
        st.active_codec = None;
        st.video_size = (0, 0);
        st.active_buttons = 0;
        st.last_cursor = None;
        st.last_drag_pos = None;
        rec
    };

    if let Some((rec, path)) = finished_recording {
        if rec.finish() {
            if let Some(overlay) = toast_overlay {
                show_toast(
                    overlay,
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                );
            }
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
    btn_record.remove_css_class("recording-active");
    if btn_record.is_active() {
        btn_record.set_active(false);
    }
    video_picture.set_paintable(Option::<&gdk::Paintable>::None);
}

fn attach_input_controllers(
    video_picture: &gtk4::Picture,
    state: Rc<RefCell<AppState>>,
    fullscreen_button: gtk4::ToggleButton,
) {
    let click = gtk4::GestureClick::builder().button(0).build();
    {
        let st = state.clone();
        let pic = video_picture.clone();
        click.connect_pressed(move |gesture, _n, x, y| {
            pic.grab_focus();
            let raw_btn = gesture.current_button();
            let mut s = st.borrow_mut();
            s.last_cursor = Some((x, y));

            if s.settings.mouse_shortcuts {
                if raw_btn == 3 {
                    s.send_control(ControlMessage::BackOrScreenOn {
                        action: KeyAction::Down,
                    });
                    return;
                }
                if raw_btn == 2 {
                    s.send_control(ControlMessage::InjectKeycode {
                        action: KeyAction::Down,
                        keycode: AKEYCODE_HOME,
                        repeat: 0,
                        meta_state: 0,
                    });
                    return;
                }
            }

            let button = mouse_button_from_gtk(raw_btn);
            if button.0 == 0 {
                return;
            }
            let Some(position) = s.map_to_device(&pic, x, y) else {
                return;
            };
            s.active_buttons |= button.0;
            s.last_drag_pos = Some(position);
            s.send_control(ControlMessage::InjectTouchEvent {
                action: MotionAction::Down,
                pointer_id: POINTER_ID_MOUSE,
                position,
                pressure: 1.0,
                action_button: button,
                buttons: MouseButtons(s.active_buttons),
            });
        });
    }
    {
        let st = state.clone();
        let pic = video_picture.clone();
        click.connect_released(move |gesture, _n, x, y| {
            let raw_btn = gesture.current_button();
            let mut s = st.borrow_mut();

            if s.settings.mouse_shortcuts {
                if raw_btn == 3 {
                    s.send_control(ControlMessage::BackOrScreenOn {
                        action: KeyAction::Up,
                    });
                    return;
                }
                if raw_btn == 2 {
                    s.send_control(ControlMessage::InjectKeycode {
                        action: KeyAction::Up,
                        keycode: AKEYCODE_HOME,
                        repeat: 0,
                        meta_state: 0,
                    });
                    return;
                }
            }

            let button = mouse_button_from_gtk(raw_btn);
            if button.0 == 0 || (s.active_buttons & button.0) == 0 {
                return;
            }
            // Clamp release coordinates so dragging outside the video rect never sticks touch down.
            let position = s.map_to_device_clamped(&pic, x, y).or(s.last_drag_pos);
            s.active_buttons &= !button.0;
            if s.active_buttons == 0 {
                s.last_drag_pos = None;
            }
            let Some(position) = position else {
                return;
            };
            s.send_control(ControlMessage::InjectTouchEvent {
                action: MotionAction::Up,
                pointer_id: POINTER_ID_MOUSE,
                position,
                pressure: 0.0,
                action_button: button,
                buttons: MouseButtons(s.active_buttons),
            });
        });
    }
    video_picture.add_controller(click);

    let motion = gtk4::EventControllerMotion::new();
    {
        let st = state.clone();
        let pic = video_picture.clone();
        motion.connect_motion(move |_, x, y| {
            let mut s = st.borrow_mut();
            s.last_cursor = Some((x, y));
            if s.active_buttons != 0 {
                let Some(position) = s.map_to_device_clamped(&pic, x, y) else {
                    return;
                };
                s.last_drag_pos = Some(position);
                let buttons = MouseButtons(s.active_buttons);
                s.send_control(ControlMessage::InjectTouchEvent {
                    action: MotionAction::Move,
                    pointer_id: POINTER_ID_MOUSE,
                    position,
                    pressure: 1.0,
                    action_button: MouseButtons::NONE,
                    buttons,
                });
            } else {
                let Some(position) = s.map_to_device(&pic, x, y) else {
                    return;
                };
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
    {
        let st = state.clone();
        motion.connect_leave(move |_| {
            st.borrow_mut().last_cursor = None;
        });
    }
    video_picture.add_controller(motion);

    let scroll = gtk4::EventControllerScroll::new(gtk4::EventControllerScrollFlags::BOTH_AXES);
    {
        let st = state.clone();
        let pic = video_picture.clone();
        scroll.connect_scroll(move |ctrl, dx, dy| {
            let s = st.borrow();
            let (vw, vh) = s.video_size;
            if vw == 0 || vh == 0 {
                return glib::Propagation::Proceed;
            }
            let pos = s
                .last_cursor
                .and_then(|(cx, cy)| s.map_to_device(&pic, cx, cy))
                .unwrap_or(Position {
                    x: (vw / 2) as i32,
                    y: (vh / 2) as i32,
                    screen_width: vw.min(u16::MAX as u32) as u16,
                    screen_height: vh.min(u16::MAX as u32) as u16,
                });
            // Smooth touchpad scrolling emits larger deltas per gesture than wheel clicks.
            let scale = match ctrl.unit() {
                gdk::ScrollUnit::Surface => 0.35,
                _ => 1.0,
            };
            s.send_control(ControlMessage::InjectScrollEvent {
                position: pos,
                h_scroll: (-dx as f32 * scale).clamp(-16.0, 16.0),
                v_scroll: (-dy as f32 * scale).clamp(-16.0, 16.0),
                buttons: MouseButtons(s.active_buttons),
            });
            glib::Propagation::Stop
        });
    }
    video_picture.add_controller(scroll);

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
    preselect_usb_serial: Option<String>,
) {
    let builder = gtk4::Builder::from_resource(&format!("{RESOURCE_PREFIX}/ui/wireless_dialog.ui"));
    let dialog: adw::Dialog = builder.object("wireless_dialog").unwrap();
    dialog.set_title("Wi-Fi");

    let wifi_stack: adw::ViewStack = builder.object("wifi_stack").unwrap();
    let qr_page: adw::ViewStackPage = builder.object("qr_page").unwrap();
    qr_page.set_title(Some(tr("QR / Code", "QR / Код")));
    let usb_page: adw::ViewStackPage = builder.object("usb_page").unwrap();
    usb_page.set_title(Some(tr("Via USB", "Через USB")));
    if preselect_usb_serial.is_some() {
        wifi_stack.set_visible_child_name("usb");
    } else {
        wifi_stack.set_visible_child_name("qr");
    }

    let tcpip_group: adw::PreferencesGroup = builder.object("tcpip_group").unwrap();
    let no_usb_group: adw::PreferencesGroup = builder.object("no_usb_group").unwrap();
    let no_usb_status: adw::StatusPage = builder.object("no_usb_status").unwrap();
    no_usb_status.set_title(tr("No USB Device", "Нет USB-телефона"));
    no_usb_status.set_description(Some(tr(
        "Plug in your phone over USB first",
        "Сначала подключите телефон кабелем USB",
    )));
    let tcpip_device_row: adw::ComboRow = builder.object("tcpip_device_row").unwrap();
    tcpip_device_row.set_title(tr("Device", "Устройство"));
    let tcpip_port_row: adw::SpinRow = builder.object("tcpip_port_row").unwrap();
    tcpip_port_row.set_title(tr("Port", "Порт"));
    let tcpip_ip_row: adw::EntryRow = builder.object("tcpip_ip_row").unwrap();
    tcpip_ip_row.set_title("IP");
    let tcpip_enable_button: gtk4::Button = builder.object("tcpip_enable_button").unwrap();
    tcpip_enable_button.set_label(tr("Open Port", "Открыть порт"));

    let connect_group: adw::PreferencesGroup = builder.object("connect_group").unwrap();
    connect_group.set_title(tr("Connect", "Подключение"));
    let connect_address_row: adw::EntryRow = builder.object("connect_address_row").unwrap();
    connect_address_row.set_title(tr("IP:port", "IP:порт"));
    let connect_button: gtk4::Button = builder.object("connect_button").unwrap();
    connect_button.set_label(tr("Connect", "Подключить"));

    let qr_group: adw::PreferencesGroup = builder.object("qr_group").unwrap();
    qr_group.set_title("QR");
    let qr_container: gtk4::Box = builder.object("qr_container").unwrap();
    let qr_status_label: gtk4::Label = builder.object("qr_status_label").unwrap();
    qr_status_label.set_label(tr(
        "Developer options → Wireless debugging → QR code",
        "Для разработчиков → Беспроводная отладка → QR-код",
    ));

    let pair_group: adw::PreferencesGroup = builder.object("pair_group").unwrap();
    pair_group.set_title(tr("Pairing", "Сопряжение"));
    let pair_address_row: adw::EntryRow = builder.object("pair_address_row").unwrap();
    pair_address_row.set_title(tr("IP:port", "IP:порт"));
    let pair_code_row: adw::EntryRow = builder.object("pair_code_row").unwrap();
    pair_code_row.set_title(tr("Code", "Код"));
    let pair_button: gtk4::Button = builder.object("pair_button").unwrap();
    pair_button.set_label(tr("Pair", "Сопрячь"));

    // Setup QR pairing widget + mDNS listener.
    let (service_name, password, qr_payload) = qr::generate_pairing_credentials();
    let qr_widget = qr::build_qr_widget(&qr_payload, 176);
    qr_container.append(&qr_widget);

    let qr_active = Arc::new(AtomicBool::new(true));
    {
        let qr_active_bg = qr_active.clone();
        let (adb, rt) = {
            let st = state.borrow();
            (st.adb(), st.rt.clone())
        };
        let (tx, rx) = async_channel::bounded(1);
        rt.spawn(async move {
            while qr_active_bg.load(Ordering::Relaxed) {
                if let Ok(services) = adb.mdns_services().await {
                    if let Some(svc) = services
                        .iter()
                        .find(|s| s.is_pairing() && s.name == service_name)
                    {
                        let pair_ip = svc
                            .address
                            .rsplit_once(':')
                            .map(|(ip, _)| ip.to_string())
                            .unwrap_or_default();
                        let res = adb.pair(&svc.address, &password).await;
                        if res.is_ok() && !pair_ip.is_empty() {
                            // Auto-connect to the device's TLS connect port right after pairing.
                            for _ in 0..4 {
                                tokio::time::sleep(Duration::from_millis(600)).await;
                                if let Ok(after) = adb.mdns_services().await {
                                    if let Some(conn) = after.into_iter().find(|s| {
                                        s.service_type.contains("_adb-tls-connect")
                                            && s.address.starts_with(&format!("{pair_ip}:"))
                                    }) {
                                        let _ = adb.connect(&conn.address).await;
                                        break;
                                    }
                                }
                            }
                        }
                        let _ = tx.send(res).await;
                        break;
                    }
                }
                tokio::time::sleep(Duration::from_millis(1500)).await;
            }
        });

        let toast_qr = toast_overlay.clone();
        let refresh_qr = ui_refresh.clone();
        let dialog_qr = dialog.clone();
        glib::spawn_future_local(async move {
            if let Ok(res) = rx.recv().await {
                match res {
                    Ok(msg) => {
                        show_toast(&toast_qr, &msg);
                        refresh_qr();
                        dialog_qr.close();
                    }
                    Err(err) => {
                        qr_status_label.set_label(&err.to_string());
                    }
                }
            }
        });
    }
    dialog.connect_closed(move |_| {
        qr_active.store(false, Ordering::Relaxed);
    });

    let usb_devices = state.borrow().online_usb_devices();
    let usb_serials: Rc<Vec<String>> =
        Rc::new(usb_devices.iter().map(|d| d.serial.clone()).collect());

    if usb_devices.is_empty() {
        tcpip_group.set_visible(false);
        no_usb_group.set_visible(true);
    } else {
        tcpip_group.set_visible(true);
        no_usb_group.set_visible(false);
        let labels: Vec<String> = usb_devices
            .iter()
            .map(|d| format!("{} ({})", d.display_name(), d.serial))
            .collect();
        let label_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
        let model = gtk4::StringList::new(&label_refs);
        tcpip_device_row.set_model(Some(&model));

        let initial_idx = preselect_usb_serial
            .as_deref()
            .and_then(|target| usb_devices.iter().position(|d| d.serial == target))
            .unwrap_or(0);
        tcpip_device_row.set_selected(initial_idx as u32);

        let fetch_ip = {
            let state = state.clone();
            let tcpip_ip_row = tcpip_ip_row.clone();
            let connect_address_row = connect_address_row.clone();
            let tcpip_port_row = tcpip_port_row.clone();
            Rc::new(move |serial: String| {
                let (adb, rt) = {
                    let st = state.borrow();
                    (st.adb(), st.rt.clone())
                };
                let (tx, rx) = async_channel::bounded(1);
                rt.spawn(async move {
                    let ip = adb.device_ip(&serial).await;
                    let _ = tx.send(ip).await;
                });
                let tcpip_ip_row = tcpip_ip_row.clone();
                let connect_address_row = connect_address_row.clone();
                let tcpip_port_row = tcpip_port_row.clone();
                glib::spawn_future_local(async move {
                    if let Ok(Some(ip)) = rx.recv().await {
                        tcpip_ip_row.set_text(&ip);
                        let port = tcpip_port_row.value() as u16;
                        if connect_address_row.text().trim().is_empty() {
                            connect_address_row.set_text(&format!("{ip}:{port}"));
                        }
                    }
                });
            })
        };

        fetch_ip(usb_devices[initial_idx].serial.clone());

        {
            let usb_serials = usb_serials.clone();
            let fetch_ip = fetch_ip.clone();
            tcpip_device_row.connect_selected_notify(move |row| {
                let idx = row.selected() as usize;
                if let Some(serial) = usb_serials.get(idx) {
                    fetch_ip(serial.clone());
                }
            });
        }

        let state_tcpip = state.clone();
        let toast_tcpip = toast_overlay.clone();
        let refresh_tcpip = ui_refresh.clone();
        let dialog_tcpip = dialog.clone();
        tcpip_enable_button.connect_clicked(move |btn| {
            let idx = tcpip_device_row.selected() as usize;
            let Some(serial) = usb_serials.get(idx).cloned() else {
                return;
            };
            let port = tcpip_port_row.value() as u16;
            let ip = tcpip_ip_row.text().trim().to_string();
            run_tcpip_and_connect(
                btn.clone(),
                state_tcpip.clone(),
                serial,
                port,
                ip,
                toast_tcpip.clone(),
                refresh_tcpip.clone(),
                Some(dialog_tcpip.clone()),
            );
        });
    }

    {
        let state = state.clone();
        let toast_overlay = toast_overlay.clone();
        let ui_refresh = ui_refresh.clone();
        let dialog = dialog.clone();
        let connect_address_row = connect_address_row.clone();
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
                match rx.recv().await {
                    Ok(Ok(msg)) => {
                        show_toast(&toast_overlay, &msg);
                        ui_refresh();
                        dialog.close();
                    }
                    Ok(Err(err)) => show_toast(&toast_overlay, &err.to_string()),
                    Err(_) => {}
                }
            });
        });
    }

    {
        let state = state.clone();
        let toast_overlay = toast_overlay.clone();
        let ui_refresh = ui_refresh.clone();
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
                match rx.recv().await {
                    Ok(Ok(msg)) => {
                        show_toast(&toast_overlay, &msg);
                        ui_refresh();
                    }
                    Ok(Err(err)) => show_toast(&toast_overlay, &err.to_string()),
                    Err(_) => {}
                }
            });
        });
    }

    // Show discovered mDNS Wi-Fi endpoints right inside Connect for instant reconnects.
    {
        let (adb, rt) = {
            let st = state.borrow();
            (st.adb(), st.rt.clone())
        };
        let (tx, rx) = async_channel::bounded(1);
        rt.spawn(async move {
            let found = adb
                .mdns_services()
                .await
                .unwrap_or_default()
                .into_iter()
                .filter(|s| s.service_type.contains("_adb-tls-connect"))
                .collect::<Vec<_>>();
            let _ = tx.send(found).await;
        });

        let connect_group = connect_group.clone();
        let connect_address_row = connect_address_row.clone();
        let state = state.clone();
        let toast_overlay = toast_overlay.clone();
        let ui_refresh = ui_refresh.clone();
        let dialog = dialog.clone();
        glib::spawn_future_local(async move {
            let Ok(services) = rx.recv().await else {
                return;
            };
            for svc in services {
                if connect_address_row.text().trim().is_empty() {
                    connect_address_row.set_text(&svc.address);
                }
                let row = adw::ActionRow::builder()
                    .title(&svc.name)
                    .subtitle(&svc.address)
                    .build();
                let btn = gtk4::Button::builder()
                    .label(tr("Connect", "Подключить"))
                    .valign(gtk4::Align::Center)
                    .build();
                btn.add_css_class("pill");
                btn.add_css_class("suggested-action");

                let addr = svc.address.clone();
                let state = state.clone();
                let toast_overlay = toast_overlay.clone();
                let ui_refresh = ui_refresh.clone();
                let dialog = dialog.clone();
                btn.connect_clicked(move |b| {
                    b.set_sensitive(false);
                    let (adb, rt) = {
                        let st = state.borrow();
                        (st.adb(), st.rt.clone())
                    };
                    let addr_bg = addr.clone();
                    let (tx2, rx2) = async_channel::bounded(1);
                    rt.spawn(async move {
                        let res = adb.connect(&addr_bg).await;
                        let _ = tx2.send(res).await;
                    });
                    let b = b.clone();
                    let toast_overlay = toast_overlay.clone();
                    let ui_refresh = ui_refresh.clone();
                    let dialog = dialog.clone();
                    glib::spawn_future_local(async move {
                        b.set_sensitive(true);
                        match rx2.recv().await {
                            Ok(Ok(msg)) => {
                                show_toast(&toast_overlay, &msg);
                                ui_refresh();
                                dialog.close();
                            }
                            Ok(Err(err)) => show_toast(&toast_overlay, &err.to_string()),
                            Err(_) => {}
                        }
                    });
                });

                row.add_suffix(&btn);
                connect_group.add(&row);
            }
        });
    }

    dialog.present(Some(parent));
}

#[derive(Clone)]
struct ProfileWidgets {
    video_codec_row: adw::ComboRow,
    max_size_row: adw::SpinRow,
    bitrate_row: adw::SpinRow,
    max_fps_row: adw::SpinRow,
    virtual_display_row: adw::SwitchRow,
    virtual_display_size_row: adw::EntryRow,
    audio_row: adw::SwitchRow,
    audio_mode_row: adw::ComboRow,
    turn_screen_off_row: adw::SwitchRow,
    stay_awake_row: adw::SwitchRow,
    show_touches_row: adw::SwitchRow,
    clipboard_autosync_row: adw::SwitchRow,
    power_off_on_close_row: adw::SwitchRow,
}

impl ProfileWidgets {
    fn load(&self, profile: &DeviceProfile) {
        let codec_idx = VideoCodec::all()
            .iter()
            .position(|c| *c == profile.video_codec())
            .unwrap_or(0) as u32;
        self.video_codec_row.set_selected(codec_idx);
        self.max_size_row.set_value(profile.max_size as f64);
        self.bitrate_row.set_value(profile.bitrate_mbps as f64);
        self.max_fps_row.set_value(profile.max_fps as f64);
        self.virtual_display_row.set_active(profile.virtual_display);
        self.virtual_display_size_row
            .set_text(&profile.virtual_display_size);
        self.audio_row.set_active(profile.audio);
        self.audio_mode_row.set_selected(profile.audio_mode.index());
        self.audio_mode_row.set_sensitive(profile.audio);
        self.turn_screen_off_row.set_active(profile.turn_screen_off);
        self.stay_awake_row.set_active(profile.stay_awake);
        self.show_touches_row.set_active(profile.show_touches);
        self.clipboard_autosync_row
            .set_active(profile.clipboard_autosync);
        self.power_off_on_close_row
            .set_active(profile.power_off_on_close);
    }

    fn read(&self, existing_camera: bool) -> DeviceProfile {
        let idx = self.video_codec_row.selected() as usize;
        let codec = VideoCodec::all()
            .get(idx)
            .map(|c| c.as_str().to_string())
            .unwrap_or_else(|| "h264".into());
        DeviceProfile {
            video_codec: codec,
            max_size: self.max_size_row.value() as u32,
            bitrate_mbps: self.bitrate_row.value() as u32,
            max_fps: self.max_fps_row.value() as u32,
            audio: self.audio_row.is_active(),
            audio_mode: AudioMode::from_index(self.audio_mode_row.selected()),
            turn_screen_off: self.turn_screen_off_row.is_active(),
            stay_awake: self.stay_awake_row.is_active(),
            show_touches: self.show_touches_row.is_active(),
            clipboard_autosync: self.clipboard_autosync_row.is_active(),
            power_off_on_close: self.power_off_on_close_row.is_active(),
            camera: existing_camera,
            virtual_display: self.virtual_display_row.is_active(),
            virtual_display_size: self.virtual_display_size_row.text().trim().to_string(),
        }
    }
    fn connect_changed<F: Fn() + 'static>(&self, on_change: Rc<F>) {
        macro_rules! hook_notify {
            ($widget:expr, $prop:ident) => {{
                let cb = on_change.clone();
                $widget.$prop(move |_| cb());
            }};
        }
        hook_notify!(self.video_codec_row, connect_selected_notify);
        hook_notify!(self.max_size_row, connect_value_notify);
        hook_notify!(self.bitrate_row, connect_value_notify);
        hook_notify!(self.max_fps_row, connect_value_notify);
        hook_notify!(self.virtual_display_row, connect_active_notify);
        hook_notify!(self.virtual_display_size_row, connect_changed);
        hook_notify!(self.audio_row, connect_active_notify);
        hook_notify!(self.audio_mode_row, connect_selected_notify);
        hook_notify!(self.turn_screen_off_row, connect_active_notify);
        hook_notify!(self.stay_awake_row, connect_active_notify);
        hook_notify!(self.show_touches_row, connect_active_notify);
        hook_notify!(self.clipboard_autosync_row, connect_active_notify);
        hook_notify!(self.power_off_on_close_row, connect_active_notify);
    }
}

fn build_profile_targets(
    settings: &AppSettings,
    devices: &[Device],
    hw_serials: &HashMap<String, String>,
) -> (Vec<Option<String>>, Vec<String>) {
    let mut keys: Vec<Option<String>> = vec![None];
    let mut labels: Vec<String> = vec![tr("Default (All)", "По умолчанию").to_string()];
    let mut seen: HashMap<String, String> = HashMap::new();

    for group in group_devices(devices, hw_serials) {
        seen.entry(group.key).or_insert(group.display_name);
    }
    for dev in &settings.recent_devices {
        let key = dev
            .hardware_serial
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| hw_serials.get(&dev.serial).cloned())
            .unwrap_or_else(|| dev.serial.clone());
        let name = if dev.name.trim().is_empty() {
            key.clone()
        } else {
            dev.name.clone()
        };
        seen.entry(key).or_insert(name);
    }
    for serial in settings.device_profiles.keys() {
        seen.entry(serial.clone()).or_insert_with(|| serial.clone());
    }

    let mut entries: Vec<(String, String)> = seen.into_iter().collect();
    entries.sort_by(|a, b| {
        a.1.to_lowercase()
            .cmp(&b.1.to_lowercase())
            .then(a.0.cmp(&b.0))
    });

    for (serial, name) in entries {
        let mark = if settings.device_profiles.contains_key(&serial) {
            "• "
        } else {
            ""
        };
        let label = if name == serial {
            format!("{mark}{serial}")
        } else {
            format!("{mark}{name} ({serial})")
        };
        keys.push(Some(serial));
        labels.push(label);
    }

    (keys, labels)
}

fn open_preferences_dialog(
    parent: &adw::ApplicationWindow,
    state: Rc<RefCell<AppState>>,
    deps_ui: DepsUi,
    toast_overlay: adw::ToastOverlay,
    ui_refresh: RefreshFn,
    initial_serial: Option<String>,
) {
    let builder =
        gtk4::Builder::from_resource(&format!("{RESOURCE_PREFIX}/ui/preferences_dialog.ui"));
    let dialog: adw::PreferencesDialog = builder.object("preferences_dialog").unwrap();
    dialog.set_title(tr("Preferences", "Настройки"));

    let prefs_page: adw::PreferencesPage = builder.object("prefs_page").unwrap();
    prefs_page.set_title(tr("Preferences", "Настройки"));

    let profile_group: adw::PreferencesGroup = builder.object("profile_group").unwrap();
    profile_group.set_title(tr("Profile", "Профиль"));
    let reset_profile_button: gtk4::Button = builder.object("reset_profile_button").unwrap();
    reset_profile_button.set_label(tr("Reset", "Сбросить"));
    let profile_row: adw::ComboRow = builder.object("profile_row").unwrap();
    profile_row.set_title(tr("Device", "Устройство"));
    let profile_preset_row: adw::ComboRow = builder.object("profile_preset_row").unwrap();
    profile_preset_row.set_title(tr("Preset", "Пресет"));
    {
        let mut preset_labels = vec![tr("Custom", "Свой").to_string()];
        for preset in Preset::all() {
            preset_labels.push(preset.label().to_string());
        }
        let refs: Vec<&str> = preset_labels.iter().map(|s| s.as_str()).collect();
        profile_preset_row.set_model(Some(&gtk4::StringList::new(&refs)));
    }

    let general_group: adw::PreferencesGroup = builder.object("general_group").unwrap();
    general_group.set_title(tr("General", "Общие"));
    let language_row: adw::ComboRow = builder.object("language_row").unwrap();
    language_row.set_title(tr("Language", "Язык"));
    language_row.set_model(Some(&gtk4::StringList::new(&[
        tr("Auto", "Авто"),
        "English",
        "Русский",
    ])));
    let updates_row: adw::ActionRow = builder.object("updates_row").unwrap();
    updates_row.set_title(tr("Updates", "Обновления"));
    let check_updates_button: gtk4::Button = builder.object("check_updates_button").unwrap();
    sync_prefs_update_button(&state, &check_updates_button);
    {
        let parent = parent.clone();
        let state = state.clone();
        let toast_overlay = toast_overlay.clone();
        let dialog_weak = dialog.downgrade();
        check_updates_button.connect_clicked(move |btn| {
            let prefs_dlg = dialog_weak.upgrade();
            let (ready_target, pending_update) = {
                let st = state.borrow();
                (st.update_ready_target.clone(), st.pending_update.clone())
            };
            if let Some(target) = ready_target {
                if let Err(err) = updater::restart_into(&target) {
                    if let Some(dlg) = prefs_dlg.as_ref() {
                        dlg.add_toast(adw::Toast::builder().title(err).timeout(5).build());
                    } else {
                        show_toast(&toast_overlay, &err);
                    }
                } else if let Some(app) = parent.application() {
                    app.quit();
                }
                return;
            }
            if let Some(info) = pending_update {
                trigger_appimage_update(
                    state.clone(),
                    &parent,
                    &toast_overlay,
                    prefs_dlg.as_ref(),
                    Some(btn),
                    info,
                );
                return;
            }
            trigger_update_check(
                state.clone(),
                &parent,
                &toast_overlay,
                prefs_dlg.as_ref(),
                Some(btn),
                true,
            );
        });
    }

    let tray_row: adw::ActionRow = builder.object("tray_row").unwrap();
    tray_row.set_title(tr("GNOME Quick Settings", "Меню GNOME (сверху справа)"));
    let tray_button: gtk4::Button = builder.object("tray_button").unwrap();
    if tray::is_gnome_available() {
        tray_row.set_visible(true);
        let sync_tray_button = {
            let tray_button = tray_button.clone();
            move || match tray::status() {
                TrayStatus::Enabled => {
                    tray_button.set_label(tr("Remove", "Убрать"));
                    tray_button.remove_css_class("suggested-action");
                    tray_button.add_css_class("destructive-action");
                }
                TrayStatus::InstalledDisabled => {
                    tray_button.set_label(tr("Enable", "Включить"));
                    tray_button.remove_css_class("destructive-action");
                    tray_button.add_css_class("suggested-action");
                }
                TrayStatus::NotInstalled => {
                    tray_button.set_label(tr("Add", "Добавить"));
                    tray_button.remove_css_class("destructive-action");
                    tray_button.add_css_class("suggested-action");
                }
            }
        };
        sync_tray_button();

        let dialog_weak = dialog.downgrade();
        tray_button.connect_clicked(move |_| {
            let msg = match tray::status() {
                TrayStatus::Enabled => match tray::remove() {
                    Ok(()) => tr("Removed from GNOME menu", "Убрано из меню GNOME").to_string(),
                    Err(e) => e,
                },
                TrayStatus::InstalledDisabled | TrayStatus::NotInstalled => {
                    match tray::install_and_enable() {
                        Ok(InstallResult::Enabled) => {
                            tr("Added to GNOME Quick Settings", "Добавлено в меню GNOME")
                                .to_string()
                        }
                        Ok(InstallResult::NeedsRelogin) => tr(
                            "Added — log out and back in once",
                            "Добавлено — перезайдите в систему",
                        )
                        .to_string(),
                        Err(e) => e,
                    }
                }
            };
            sync_tray_button();
            let toast = adw::Toast::builder().title(msg).timeout(4).build();
            if let Some(dlg) = dialog_weak.upgrade() {
                dlg.add_toast(toast);
            }
        });
    }

    let video_group: adw::PreferencesGroup = builder.object("video_group").unwrap();
    video_group.set_title(tr("Video", "Видео"));
    let video_codec_row: adw::ComboRow = builder.object("video_codec_row").unwrap();
    video_codec_row.set_title(tr("Codec", "Кодек"));
    let max_size_row: adw::SpinRow = builder.object("max_size_row").unwrap();
    max_size_row.set_title(tr("Max Resolution", "Разрешение"));
    let bitrate_row: adw::SpinRow = builder.object("bitrate_row").unwrap();
    bitrate_row.set_title(tr("Bitrate (Mbps)", "Битрейт (Мбит/с)"));
    let max_fps_row: adw::SpinRow = builder.object("max_fps_row").unwrap();
    max_fps_row.set_title(tr("Max FPS", "FPS"));
    let record_format_row: adw::ComboRow = builder.object("record_format_row").unwrap();
    record_format_row.set_title(tr("Recording Format", "Формат записи"));
    let recordings_folder_row: adw::ActionRow = builder.object("recordings_folder_row").unwrap();
    recordings_folder_row.set_title(tr("Recordings Folder", "Папка записей"));
    let open_recordings_button: gtk4::Button = builder.object("open_recordings_button").unwrap();
    open_recordings_button.set_tooltip_text(Some(tr("Open", "Открыть")));
    {
        let parent = parent.clone();
        open_recordings_button.connect_clicked(move |_| open_recordings_folder(&parent));
    }

    let display_group: adw::PreferencesGroup = builder.object("display_group").unwrap();
    display_group.set_title(tr("Display", "Дисплей"));
    let virtual_display_row: adw::SwitchRow = builder.object("virtual_display_row").unwrap();
    virtual_display_row.set_title(tr("Virtual Display", "Виртуальный дисплей"));
    let virtual_display_size_row: adw::EntryRow =
        builder.object("virtual_display_size_row").unwrap();
    virtual_display_size_row.set_title(tr("Size (WxH/DPI)", "Размер (WxH/DPI)"));

    let audio_control_group: adw::PreferencesGroup = builder.object("audio_control_group").unwrap();
    audio_control_group.set_title(tr("Control", "Управление"));
    let audio_row: adw::SwitchRow = builder.object("audio_row").unwrap();
    audio_row.set_title(tr("Audio", "Звук"));
    let audio_mode_row: adw::ComboRow = builder.object("audio_mode_row").unwrap();
    audio_mode_row.set_title(tr("Audio Source", "Источник звука"));
    audio_mode_row.set_model(Some(&gtk4::StringList::new(&[
        tr("PC only", "Только ПК"),
        tr("Phone & PC", "Телефон и ПК"),
        tr("Microphone", "Микрофон"),
    ])));
    {
        let mode_row = audio_mode_row.clone();
        audio_row.connect_active_notify(move |sw| {
            mode_row.set_sensitive(sw.is_active());
        });
    }
    let mouse_shortcuts_row: adw::SwitchRow = builder.object("mouse_shortcuts_row").unwrap();
    mouse_shortcuts_row.set_title(tr("Mouse Shortcuts", "ПКМ Назад / СКМ Домой"));
    let turn_screen_off_row: adw::SwitchRow = builder.object("turn_screen_off_row").unwrap();
    turn_screen_off_row.set_title(tr("Screen Off", "Экран выкл"));
    let stay_awake_row: adw::SwitchRow = builder.object("stay_awake_row").unwrap();
    stay_awake_row.set_title(tr("Stay Awake", "Не засыпать"));
    let show_touches_row: adw::SwitchRow = builder.object("show_touches_row").unwrap();
    show_touches_row.set_title(tr("Show Touches", "Касания"));
    let clipboard_autosync_row: adw::SwitchRow = builder.object("clipboard_autosync_row").unwrap();
    clipboard_autosync_row.set_title(tr("Clipboard Sync", "Буфер обмена"));
    let power_off_on_close_row: adw::SwitchRow = builder.object("power_off_on_close_row").unwrap();
    power_off_on_close_row.set_title(tr("Lock on Close", "Блокировка при выходе"));

    let paths_group: adw::PreferencesGroup = builder.object("paths_group").unwrap();
    paths_group.set_title(tr("Paths", "Пути"));
    let server_path_row: adw::EntryRow = builder.object("server_path_row").unwrap();
    let download_server_button: gtk4::Button = builder.object("download_server_button").unwrap();
    download_server_button.set_tooltip_text(Some(tr("Download", "Скачать")));
    let adb_path_row: adw::EntryRow = builder.object("adb_path_row").unwrap();
    let download_adb_button: gtk4::Button = builder.object("download_adb_button").unwrap();
    download_adb_button.set_tooltip_text(Some(tr("Download", "Скачать")));

    {
        let state_c = state.clone();
        let deps_c = deps_ui.clone();
        let toast_c = toast_overlay.clone();
        let row_c = server_path_row.clone();
        let dialog_weak = dialog.downgrade();
        download_server_button.connect_clicked(move |btn| {
            let prefs_dlg = dialog_weak.upgrade();
            download_server_action(
                btn.clone(),
                state_c.clone(),
                deps_c.clone(),
                toast_c.clone(),
                prefs_dlg,
                Some(row_c.clone()),
            );
        });
    }
    {
        let state_c = state.clone();
        let deps_c = deps_ui.clone();
        let toast_c = toast_overlay.clone();
        let refresh_c = ui_refresh.clone();
        let row_c = adb_path_row.clone();
        let dialog_weak = dialog.downgrade();
        download_adb_button.connect_clicked(move |btn| {
            let prefs_dlg = dialog_weak.upgrade();
            download_adb_action(
                btn.clone(),
                state_c.clone(),
                deps_c.clone(),
                toast_c.clone(),
                prefs_dlg,
                Some(refresh_c.clone()),
                Some(row_c.clone()),
            );
        });
    }

    let widgets = ProfileWidgets {
        video_codec_row,
        max_size_row,
        bitrate_row,
        max_fps_row,
        virtual_display_row,
        virtual_display_size_row,
        audio_row,
        audio_mode_row,
        turn_screen_off_row,
        stay_awake_row,
        show_touches_row,
        clipboard_autosync_row,
        power_off_on_close_row,
    };

    // Build profile target list: Global + connected + recent + saved per-device profiles.
    let (targets_vec, initial_idx) = {
        let st = state.borrow();
        let (keys, labels) = build_profile_targets(&st.settings, &st.devices, &st.hw_serials);
        let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
        profile_row.set_model(Some(&gtk4::StringList::new(&refs)));
        let idx = initial_serial
            .as_deref()
            .and_then(|s| keys.iter().position(|k| k.as_deref() == Some(s)))
            .unwrap_or(0);
        (keys, idx)
    };
    let targets: Rc<Vec<Option<String>>> = Rc::new(targets_vec);

    let initial_target = targets.get(initial_idx).cloned().unwrap_or(None);
    let current_target: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(initial_target.clone()));
    let loading: Rc<Cell<bool>> = Rc::new(Cell::new(true));
    let dirty: Rc<Cell<bool>> = Rc::new(Cell::new(false));
    let edited_camera: Rc<Cell<bool>> = Rc::new(Cell::new(false));

    let sync_scope_visibility = {
        let general_group = general_group.clone();
        let paths_group = paths_group.clone();
        let record_format_row = record_format_row.clone();
        let recordings_folder_row = recordings_folder_row.clone();
        let mouse_shortcuts_row = mouse_shortcuts_row.clone();
        move |is_global: bool| {
            general_group.set_visible(is_global);
            paths_group.set_visible(is_global);
            record_format_row.set_visible(is_global);
            recordings_folder_row.set_visible(is_global);
            mouse_shortcuts_row.set_visible(is_global);
        }
    };

    // Dedicated single-device mode when opened straight from a phone row's gear button.
    if let Some(serial) = initial_target.as_deref() {
        let device_name = {
            let st = state.borrow();
            group_devices(&st.devices, &st.hw_serials)
                .into_iter()
                .find(|g| g.key == serial)
                .map(|g| g.display_name)
                .or_else(|| {
                    st.settings
                        .recent_devices
                        .iter()
                        .find(|d| {
                            d.hardware_serial.as_deref() == Some(serial) || d.serial == serial
                        })
                        .map(|d| d.name.clone())
                })
                .unwrap_or_else(|| serial.to_string())
        };
        dialog.set_title(&device_name);
        profile_group.set_title(serial);
        profile_row.set_visible(false);
    }
    sync_scope_visibility(initial_target.is_none());

    let sync_reset_btn = {
        let state = state.clone();
        let reset_btn = reset_profile_button.clone();
        let current_target = current_target.clone();
        let dirty = dirty.clone();
        move || {
            let show = match current_target.borrow().as_deref() {
                Some(serial) => {
                    dirty.get() || state.borrow().settings.device_profiles.contains_key(serial)
                }
                None => false,
            };
            reset_btn.set_visible(show);
        }
    };

    let sync_target_labels = {
        let state = state.clone();
        let profile_row = profile_row.clone();
        let targets = targets.clone();
        let loading = loading.clone();
        move |selected_idx: u32| {
            let st = state.borrow();
            let (keys, labels) = build_profile_targets(&st.settings, &st.devices, &st.hw_serials);
            if keys == *targets {
                let was_loading = loading.replace(true);
                let refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
                profile_row.set_model(Some(&gtk4::StringList::new(&refs)));
                profile_row.set_selected(selected_idx);
                loading.set(was_loading);
            }
        }
    };

    let initial_lang = {
        let st = state.borrow();
        language_row.set_selected(st.settings.language.index());
        record_format_row.set_selected(st.settings.record_format.index());
        mouse_shortcuts_row.set_active(st.settings.mouse_shortcuts);
        server_path_row.set_text(&st.settings.scrcpy_server_path);
        adb_path_row.set_text(&st.settings.adb_path);
        profile_row.set_selected(initial_idx as u32);
        let prof = match &initial_target {
            Some(serial) => st.settings.effective_profile(serial),
            None => st.settings.global_profile(),
        };
        edited_camera.set(prof.camera);
        widgets.load(&prof);
        let preset_idx = match &initial_target {
            Some(_) => 0,
            None => (st.settings.active_preset.index() + 1) as u32,
        };
        profile_preset_row.set_selected(preset_idx);
        st.settings.language
    };
    loading.set(false);
    sync_reset_btn();

    // Mark profile dirty when the user actually edits a setting.
    {
        let loading = loading.clone();
        let dirty = dirty.clone();
        let preset_row = profile_preset_row.clone();
        let sync_reset_btn = sync_reset_btn.clone();
        let on_change = Rc::new(move || {
            if loading.get() {
                return;
            }
            dirty.set(true);
            let was = loading.replace(true);
            preset_row.set_selected(0);
            loading.set(was);
            sync_reset_btn();
        });
        widgets.connect_changed(on_change);
    }

    // Apply a preset directly to the currently selected device or global defaults.
    {
        let loading = loading.clone();
        let dirty = dirty.clone();
        let widgets = widgets.clone();
        let edited_camera = edited_camera.clone();
        let sync_reset_btn = sync_reset_btn.clone();
        profile_preset_row.connect_selected_notify(move |row| {
            if loading.get() {
                return;
            }
            let sel = row.selected() as usize;
            if sel == 0 {
                return;
            }
            let Some(&preset) = Preset::all().get(sel - 1) else {
                return;
            };
            let mut prof = widgets.read(edited_camera.get());
            preset.apply_to_profile(&mut prof);
            edited_camera.set(prof.camera);
            let was = loading.replace(true);
            widgets.load(&prof);
            loading.set(was);
            dirty.set(true);
            sync_reset_btn();
        });
    }

    // Reset the selected device back to global default settings.
    {
        let state = state.clone();
        let current_target = current_target.clone();
        let loading = loading.clone();
        let dirty = dirty.clone();
        let edited_camera = edited_camera.clone();
        let widgets = widgets.clone();
        let profile_row = profile_row.clone();
        let profile_preset_row = profile_preset_row.clone();
        let sync_reset_btn = sync_reset_btn.clone();
        let sync_target_labels = sync_target_labels.clone();
        let dialog_weak = dialog.downgrade();
        reset_profile_button.connect_clicked(move |_| {
            let Some(serial) = current_target.borrow().clone() else {
                return;
            };
            let global = {
                let mut st = state.borrow_mut();
                st.settings.device_profiles.remove(&serial);
                st.settings.save();
                st.settings.global_profile()
            };
            dirty.set(false);
            edited_camera.set(global.camera);
            let was = loading.replace(true);
            widgets.load(&global);
            profile_preset_row.set_selected(0);
            loading.set(was);
            sync_target_labels(profile_row.selected());
            sync_reset_btn();
            if let Some(dlg) = dialog_weak.upgrade() {
                dlg.add_toast(
                    adw::Toast::builder()
                        .title(tr("Reset to default", "Сброшено к общим настройкам"))
                        .timeout(3)
                        .build(),
                );
            }
        });
    }

    // Switch active profile cleanly when user changes "Device".
    {
        let state = state.clone();
        let targets = targets.clone();
        let current_target = current_target.clone();
        let widgets = widgets.clone();
        let loading = loading.clone();
        let dirty = dirty.clone();
        let edited_camera = edited_camera.clone();
        let profile_preset_row = profile_preset_row.clone();
        let sync_reset_btn = sync_reset_btn.clone();
        let sync_target_labels = sync_target_labels.clone();
        let sync_scope_visibility = sync_scope_visibility.clone();
        profile_row.connect_selected_notify(move |row| {
            if loading.get() {
                return;
            }
            let selected_idx = row.selected();
            let mut saved_prev = false;
            let next = targets.get(selected_idx as usize).cloned().unwrap_or(None);

            let (next_profile, global_preset_idx) = {
                let mut st = state.borrow_mut();
                if dirty.get() {
                    let prev = current_target.borrow().clone();
                    let edited = widgets.read(edited_camera.get());
                    match prev {
                        Some(serial) => {
                            st.settings.device_profiles.insert(serial, edited);
                            saved_prev = true;
                        }
                        None => st.settings.apply_global_profile(edited),
                    }
                    st.settings.save();
                }

                let np = match &next {
                    Some(serial) => st.settings.effective_profile(serial),
                    None => st.settings.global_profile(),
                };
                let p_idx = match &next {
                    Some(_) => 0,
                    None => (st.settings.active_preset.index() + 1) as u32,
                };
                (np, p_idx)
            };

            let is_global = next.is_none();
            *current_target.borrow_mut() = next;
            dirty.set(false);
            edited_camera.set(next_profile.camera);
            let was = loading.replace(true);
            widgets.load(&next_profile);
            profile_preset_row.set_selected(global_preset_idx);
            sync_scope_visibility(is_global);
            loading.set(was);
            if saved_prev {
                sync_target_labels(selected_idx);
            }
            sync_reset_btn();
        });
    }

    dialog.connect_closed(move |_| {
        let new_lang = Language::from_index(language_row.selected());
        let mut st = state.borrow_mut();
        st.settings.language = new_lang;
        st.settings.record_format = RecordFormat::from_index(record_format_row.selected());
        st.settings.mouse_shortcuts = mouse_shortcuts_row.is_active();
        i18n::set(new_lang);

        if dirty.get() {
            let target = current_target.borrow().clone();
            let edited = widgets.read(edited_camera.get());
            match target {
                Some(serial) => {
                    st.settings.device_profiles.insert(serial, edited);
                }
                None => st.settings.apply_global_profile(edited),
            }
        }

        let server_path = server_path_row.text().trim().to_string();
        if !server_path.is_empty() {
            st.settings.scrcpy_server_path = server_path;
        }
        let adb_path = adb_path_row.text().trim().to_string();
        if !adb_path.is_empty() {
            st.settings.adb_path = adb_path;
        }
        st.settings.save();
        drop(st);

        update_deps_banner(&state, &deps_ui);
        ui_refresh();

        if new_lang != initial_lang {
            show_toast(
                &toast_overlay,
                tr("Restart to apply language", "Перезапустите для смены языка"),
            );
        }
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
        .build();
    about.add_link("GitHub", "https://github.com/thedreamty/periscope");
    about.add_link(tr("Releases", "Релизы"), RELEASES_PAGE_URL);
    about.present(Some(parent));
}

fn sync_prefs_update_button(state: &Rc<RefCell<AppState>>, btn: &gtk4::Button) {
    let st = state.borrow();
    if st.update_ready_target.is_some() {
        btn.set_label(tr("Restart", "Перезапустить"));
        btn.add_css_class("suggested-action");
    } else if let Some(info) = &st.pending_update {
        let label = if i18n::is_ru() {
            format!("Обновить {}", info.version)
        } else {
            format!("Update {}", info.version)
        };
        btn.set_label(&label);
        btn.add_css_class("suggested-action");
    } else {
        btn.set_label(tr("Check", "Проверить"));
        btn.remove_css_class("suggested-action");
    }
}

fn post_toast(
    toast_overlay: &adw::ToastOverlay,
    prefs_dialog: Option<&adw::PreferencesDialog>,
    toast: adw::Toast,
) {
    if let Some(dlg) = prefs_dialog {
        dlg.add_toast(toast);
    } else {
        toast_overlay.add_toast(toast);
    }
}

fn trigger_update_check(
    state: Rc<RefCell<AppState>>,
    parent: &adw::ApplicationWindow,
    toast_overlay: &adw::ToastOverlay,
    prefs_dialog: Option<&adw::PreferencesDialog>,
    button: Option<&gtk4::Button>,
    interactive: bool,
) {
    if let Some(btn) = button {
        btn.set_sensitive(false);
        btn.set_label(tr("Checking…", "Проверка…"));
    }
    let rt = state.borrow().rt.clone();
    let (tx, rx) = async_channel::bounded(1);
    rt.spawn(async move {
        let res = updater::check_for_updates(env!("CARGO_PKG_VERSION")).await;
        let _ = tx.send(res).await;
    });

    let parent = parent.clone();
    let toast_overlay = toast_overlay.clone();
    let prefs_weak = prefs_dialog.map(|d| d.downgrade());
    let btn_clone = button.cloned();
    glib::spawn_future_local(async move {
        let received = rx.recv().await;
        if let Some(btn) = &btn_clone {
            btn.set_sensitive(true);
        }
        let Ok(result) = received else {
            if let Some(btn) = &btn_clone {
                sync_prefs_update_button(&state, btn);
            }
            return;
        };
        let prefs_opt = prefs_weak.as_ref().and_then(|w| w.upgrade());
        match result {
            Ok(UpdateStatus::Available {
                version,
                url,
                appimage_url,
                sha256_url,
            }) => {
                let self_update =
                    match (appimage_url, sha256_url, updater::detect_appimage_target()) {
                        (Some(appimage_url), Some(sha256_url), Some(target)) => {
                            Some(SelfUpdateInfo {
                                version: version.clone(),
                                appimage_url,
                                sha256_url,
                                target,
                            })
                        }
                        _ => None,
                    };
                state.borrow_mut().pending_update = self_update.clone();
                if let Some(btn) = &btn_clone {
                    sync_prefs_update_button(&state, btn);
                }

                let title = if i18n::is_ru() {
                    format!("Доступно обновление {version}")
                } else {
                    format!("Update available: {version}")
                };

                if let Some(info) = self_update {
                    let toast = adw::Toast::builder()
                        .title(title)
                        .button_label(tr("Update", "Обновить"))
                        .timeout(10)
                        .build();
                    let state_c = state.clone();
                    let parent_c = parent.clone();
                    let overlay_c = toast_overlay.clone();
                    let prefs_weak_c = prefs_weak.clone();
                    let btn_c = btn_clone.clone();
                    toast.connect_button_clicked(move |_| {
                        let dlg = prefs_weak_c.as_ref().and_then(|w| w.upgrade());
                        trigger_appimage_update(
                            state_c.clone(),
                            &parent_c,
                            &overlay_c,
                            dlg.as_ref(),
                            btn_c.as_ref(),
                            info.clone(),
                        );
                    });
                    post_toast(&toast_overlay, prefs_opt.as_ref(), toast);
                } else {
                    let toast = adw::Toast::builder()
                        .title(title)
                        .button_label(tr("Open", "Открыть"))
                        .timeout(8)
                        .build();
                    toast.connect_button_clicked(move |_| {
                        let launcher = gtk4::UriLauncher::new(&url);
                        launcher.launch(Some(&parent), gio::Cancellable::NONE, |_| {});
                    });
                    post_toast(&toast_overlay, prefs_opt.as_ref(), toast);
                }
            }
            Ok(UpdateStatus::UpToDate) => {
                state.borrow_mut().pending_update = None;
                if let Some(btn) = &btn_clone {
                    sync_prefs_update_button(&state, btn);
                }
                if interactive {
                    let toast = adw::Toast::builder()
                        .title(tr("Up to date", "Установлена последняя версия"))
                        .timeout(3)
                        .build();
                    post_toast(&toast_overlay, prefs_opt.as_ref(), toast);
                }
            }
            Err(err) => {
                if let Some(btn) = &btn_clone {
                    sync_prefs_update_button(&state, btn);
                }
                if interactive {
                    let toast = adw::Toast::builder().title(err).timeout(4).build();
                    post_toast(&toast_overlay, prefs_opt.as_ref(), toast);
                }
            }
        }
    });
}

fn trigger_appimage_update(
    state: Rc<RefCell<AppState>>,
    parent: &adw::ApplicationWindow,
    toast_overlay: &adw::ToastOverlay,
    prefs_dialog: Option<&adw::PreferencesDialog>,
    button: Option<&gtk4::Button>,
    info: SelfUpdateInfo,
) {
    if let Some(btn) = button {
        btn.set_sensitive(false);
        btn.set_label(tr("Downloading…", "Скачивание…"));
    } else {
        post_toast(
            toast_overlay,
            prefs_dialog,
            adw::Toast::builder()
                .title(tr("Downloading update…", "Скачивание обновления…"))
                .timeout(4)
                .build(),
        );
    }

    let rt = state.borrow().rt.clone();
    let (tx, rx) = async_channel::bounded(1);
    let url = info.appimage_url.clone();
    let sha_url = info.sha256_url.clone();
    let target = info.target.clone();
    rt.spawn(async move {
        let res = updater::install_appimage_update(&url, &sha_url, &target).await;
        let _ = tx.send(res).await;
    });

    let parent = parent.clone();
    let toast_overlay = toast_overlay.clone();
    let prefs_weak = prefs_dialog.map(|d| d.downgrade());
    let btn_clone = button.cloned();
    glib::spawn_future_local(async move {
        let received = rx.recv().await;
        if let Some(btn) = &btn_clone {
            btn.set_sensitive(true);
        }
        let prefs_opt = prefs_weak.as_ref().and_then(|w| w.upgrade());
        match received {
            Ok(Ok(())) => {
                {
                    let mut st = state.borrow_mut();
                    st.pending_update = None;
                    st.update_ready_target = Some(info.target.clone());
                }
                if let Some(btn) = &btn_clone {
                    sync_prefs_update_button(&state, btn);
                }
                let title = if i18n::is_ru() {
                    format!("Обновлено до {}", info.version)
                } else {
                    format!("Updated to {}", info.version)
                };
                let toast = adw::Toast::builder()
                    .title(title)
                    .button_label(tr("Restart", "Перезапустить"))
                    .timeout(0)
                    .build();
                let target_c = info.target.clone();
                let parent_c = parent.clone();
                let overlay_c = toast_overlay.clone();
                toast.connect_button_clicked(move |_| {
                    if let Err(err) = updater::restart_into(&target_c) {
                        show_toast(&overlay_c, &err);
                    } else if let Some(app) = parent_c.application() {
                        app.quit();
                    }
                });
                post_toast(&toast_overlay, prefs_opt.as_ref(), toast);
            }
            Ok(Err(err)) => {
                if let Some(btn) = &btn_clone {
                    sync_prefs_update_button(&state, btn);
                }
                let toast = adw::Toast::builder().title(err).timeout(6).build();
                post_toast(&toast_overlay, prefs_opt.as_ref(), toast);
            }
            Err(_) => {
                if let Some(btn) = &btn_clone {
                    sync_prefs_update_button(&state, btn);
                }
            }
        }
    });
}

fn show_adb_error_toast(
    overlay: &adw::ToastOverlay,
    message: &str,
    state: Rc<RefCell<AppState>>,
    deps_ui: DepsUi,
    ui_refresh: Option<RefreshFn>,
) {
    let toast = adw::Toast::builder()
        .title(message)
        .button_label(tr("Download adb", "Скачать adb"))
        .timeout(8)
        .build();
    let overlay_c = overlay.clone();
    toast.connect_button_clicked(move |_| {
        download_adb_action(
            deps_ui.adb_button.clone(),
            state.clone(),
            deps_ui.clone(),
            overlay_c.clone(),
            None,
            ui_refresh.clone(),
            None,
        );
    });
    overlay.add_toast(toast);
}

fn show_toast(overlay: &adw::ToastOverlay, message: &str) {
    let toast = adw::Toast::builder().title(message).timeout(3).build();
    overlay.add_toast(toast);
}

fn update_deps_banner(state: &Rc<RefCell<AppState>>, ui: &DepsUi) {
    let report = {
        let mut st = state.borrow_mut();
        let r = deps::check_all(&st.settings.adb_path, &st.settings.scrcpy_server_path);
        let mut changed = false;
        if let Some(resolved) = r.adb.resolved_path() {
            if st.settings.adb_path != resolved {
                st.settings.adb_path = resolved.to_string();
                changed = true;
            }
        }
        if let Some(resolved) = r.scrcpy_server.resolved_path() {
            if st.settings.scrcpy_server_path != resolved {
                st.settings.scrcpy_server_path = resolved.to_string();
                changed = true;
            }
        }
        if changed {
            st.settings.save();
        }
        r
    };

    if report.all_ok() {
        ui.group.set_visible(false);
        return;
    }

    let adb_bad = !report.adb.is_ok();
    let srv_bad = !report.scrcpy_server.is_ok();

    ui.group.set_visible(true);
    ui.download_all_button.set_visible(adb_bad && srv_bad);

    ui.adb_row.set_visible(adb_bad);
    match &report.adb {
        DepStatus::Broken { reason, .. } => {
            ui.adb_row.set_subtitle(reason);
        }
        DepStatus::Missing => {
            ui.adb_row.set_subtitle(tr("Not found", "Не найден"));
        }
        DepStatus::Ok(_) => {}
    }

    ui.server_row.set_visible(srv_bad);
    if srv_bad {
        ui.server_row.set_subtitle(tr("Not found", "Не найден"));
    }
}

fn download_adb_action(
    btn: gtk4::Button,
    state: Rc<RefCell<AppState>>,
    deps_ui: DepsUi,
    toast_overlay: adw::ToastOverlay,
    prefs_dialog: Option<adw::PreferencesDialog>,
    ui_refresh: Option<RefreshFn>,
    entry_row: Option<adw::EntryRow>,
) {
    let prev_label = btn.label();
    btn.set_sensitive(false);
    if prev_label.is_some() {
        btn.set_label(tr("Downloading…", "Скачивание…"));
    }
    deps_ui
        .adb_row
        .set_subtitle(tr("Downloading…", "Скачивание…"));

    let rt = state.borrow().rt.clone();
    let (tx, rx) = async_channel::bounded(1);
    rt.spawn(async move {
        let res = deps::download_adb().await;
        let _ = tx.send(res).await;
    });

    glib::spawn_future_local(async move {
        let received = rx.recv().await;
        btn.set_sensitive(true);
        if let Some(label) = prev_label {
            btn.set_label(&label);
        }
        match received {
            Ok(Ok(path)) => {
                {
                    let mut st = state.borrow_mut();
                    st.settings.adb_path = path.clone();
                    st.settings.save();
                }
                if let Some(row) = entry_row {
                    row.set_text(&path);
                }
                update_deps_banner(&state, &deps_ui);
                if let Some(refresh) = ui_refresh {
                    refresh();
                }
                post_toast(
                    &toast_overlay,
                    prefs_dialog.as_ref(),
                    adw::Toast::builder()
                        .title(tr("adb installed", "adb установлен"))
                        .timeout(3)
                        .build(),
                );
            }
            Ok(Err(err)) => {
                deps_ui.adb_row.set_subtitle(&err);
                post_toast(
                    &toast_overlay,
                    prefs_dialog.as_ref(),
                    adw::Toast::builder()
                        .title(format!("adb: {err}"))
                        .timeout(6)
                        .build(),
                );
            }
            Err(_) => {
                update_deps_banner(&state, &deps_ui);
            }
        }
    });
}

fn download_server_action(
    btn: gtk4::Button,
    state: Rc<RefCell<AppState>>,
    deps_ui: DepsUi,
    toast_overlay: adw::ToastOverlay,
    prefs_dialog: Option<adw::PreferencesDialog>,
    entry_row: Option<adw::EntryRow>,
) {
    let prev_label = btn.label();
    btn.set_sensitive(false);
    if prev_label.is_some() {
        btn.set_label(tr("Downloading…", "Скачивание…"));
    }
    deps_ui
        .server_row
        .set_subtitle(tr("Downloading…", "Скачивание…"));

    let rt = state.borrow().rt.clone();
    let (tx, rx) = async_channel::bounded(1);
    rt.spawn(async move {
        let res = deps::download_scrcpy_server().await;
        let _ = tx.send(res).await;
    });

    glib::spawn_future_local(async move {
        let received = rx.recv().await;
        btn.set_sensitive(true);
        if let Some(label) = prev_label {
            btn.set_label(&label);
        }
        match received {
            Ok(Ok(path)) => {
                {
                    let mut st = state.borrow_mut();
                    st.settings.scrcpy_server_path = path.clone();
                    st.settings.save();
                }
                if let Some(row) = entry_row {
                    row.set_text(&path);
                }
                update_deps_banner(&state, &deps_ui);
                post_toast(
                    &toast_overlay,
                    prefs_dialog.as_ref(),
                    adw::Toast::builder()
                        .title(tr("scrcpy-server installed", "scrcpy-server установлен"))
                        .timeout(3)
                        .build(),
                );
            }
            Ok(Err(err)) => {
                deps_ui.server_row.set_subtitle(&err);
                post_toast(
                    &toast_overlay,
                    prefs_dialog.as_ref(),
                    adw::Toast::builder()
                        .title(format!("scrcpy-server: {err}"))
                        .timeout(6)
                        .build(),
                );
            }
            Err(_) => {
                update_deps_banner(&state, &deps_ui);
            }
        }
    });
}

fn download_all_missing_action(
    btn: gtk4::Button,
    state: Rc<RefCell<AppState>>,
    deps_ui: DepsUi,
    toast_overlay: adw::ToastOverlay,
    ui_refresh: RefreshFn,
) {
    let (need_adb, need_server, rt) = {
        let st = state.borrow();
        let report = deps::check_all(&st.settings.adb_path, &st.settings.scrcpy_server_path);
        (
            !report.adb.is_ok(),
            !report.scrcpy_server.is_ok(),
            st.rt.clone(),
        )
    };
    if !need_adb && !need_server {
        update_deps_banner(&state, &deps_ui);
        return;
    }

    btn.set_sensitive(false);
    btn.set_label(tr("Downloading…", "Скачивание…"));
    deps_ui.adb_button.set_sensitive(false);
    deps_ui.server_button.set_sensitive(false);
    if need_adb {
        deps_ui
            .adb_row
            .set_subtitle(tr("Downloading…", "Скачивание…"));
    }
    if need_server {
        deps_ui
            .server_row
            .set_subtitle(tr("Downloading…", "Скачивание…"));
    }

    let (tx, rx) = async_channel::bounded(1);
    rt.spawn(async move {
        let adb_res = if need_adb {
            Some(deps::download_adb().await)
        } else {
            None
        };
        let srv_res = if need_server {
            Some(deps::download_scrcpy_server().await)
        } else {
            None
        };
        let _ = tx.send((adb_res, srv_res)).await;
    });

    glib::spawn_future_local(async move {
        let received = rx.recv().await;
        btn.set_sensitive(true);
        btn.set_label(tr("Download All", "Скачать всё"));
        deps_ui.adb_button.set_sensitive(true);
        deps_ui.server_button.set_sensitive(true);

        let Ok((adb_res, srv_res)) = received else {
            update_deps_banner(&state, &deps_ui);
            return;
        };
        let mut errors = Vec::new();
        {
            let mut st = state.borrow_mut();
            if let Some(res) = adb_res {
                match res {
                    Ok(path) => st.settings.adb_path = path,
                    Err(e) => {
                        deps_ui.adb_row.set_subtitle(&e);
                        errors.push(format!("adb: {e}"));
                    }
                }
            }
            if let Some(res) = srv_res {
                match res {
                    Ok(path) => st.settings.scrcpy_server_path = path,
                    Err(e) => {
                        deps_ui.server_row.set_subtitle(&e);
                        errors.push(format!("scrcpy-server: {e}"));
                    }
                }
            }
            st.settings.save();
        }
        update_deps_banner(&state, &deps_ui);
        ui_refresh();

        if errors.is_empty() {
            show_toast(
                &toast_overlay,
                tr("Components installed", "Компоненты установлены"),
            );
        } else {
            show_toast(&toast_overlay, &errors.join(" · "));
        }
    });
}

fn save_screenshot(png_bytes: &[u8]) -> Result<PathBuf, std::io::Error> {
    let dir = glib::user_special_dir(glib::UserDirectory::Pictures)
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

fn recordings_dir() -> PathBuf {
    glib::user_special_dir(glib::UserDirectory::Videos)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Videos")))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn open_recordings_folder(parent: &adw::ApplicationWindow) {
    let dir = recordings_dir();
    let _ = std::fs::create_dir_all(&dir);
    let file = gio::File::for_path(dir);
    let launcher = gtk4::FileLauncher::new(Some(&file));
    launcher.launch(Some(parent), gio::Cancellable::NONE, |_| {});
}

fn recording_output_path(format: RecordFormat) -> Result<PathBuf, std::io::Error> {
    let dir = recordings_dir();
    std::fs::create_dir_all(&dir)?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok(dir.join(format!("Periscope-{ts}.{}", format.extension())))
}
