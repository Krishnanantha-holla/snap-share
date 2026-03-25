use adw::prelude::*;
use adw::{Application, ApplicationWindow, HeaderBar};
use gtk::glib::ControlFlow;
use gtk::{
    Align, Box, Button, CheckButton, CssProvider, DropTarget, Entry, Frame, Label, ListBox,
    ListBoxRow, MenuButton, Orientation, Popover, ScrolledWindow, SelectionMode, Separator,
    Stack, StackSwitcher,
};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc as tokio_mpsc;

const WIFI_LISTEN_ADDR: &str = "0.0.0.0:7878";
const KNOWN_DEVICES_FILE: &str = "known_devices.json";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Transport {
    Bluetooth,
    Wifi,
}

impl std::fmt::Display for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Transport::Bluetooth => write!(f, "Bluetooth"),
            Transport::Wifi => write!(f, "Wi-Fi"),
        }
    }
}

#[derive(Clone, Debug)]
struct DeviceInfo {
    id: String,
    name: String,
    paired: bool,
    connected: bool,
    battery: Option<u8>,
    transport: Transport,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum StoredTransport {
    Bluetooth,
    Wifi,
}

impl std::fmt::Display for StoredTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoredTransport::Bluetooth => write!(f, "Bluetooth"),
            StoredTransport::Wifi => write!(f, "Wi-Fi"),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct KnownDeviceRecord {
    id: String,
    name: String,
    transport: StoredTransport,
}

#[derive(Clone, Debug)]
enum MediaAction {
    Previous,
    PlayPause,
    Next,
}

impl MediaAction {
    fn protocol_value(&self) -> &'static str {
        match self {
            MediaAction::Previous => "previous",
            MediaAction::PlayPause => "play_pause",
            MediaAction::Next => "next",
        }
    }
}

#[derive(Clone, Debug)]
enum AppCommand {
    ScanBluetooth,
    PairOrConnectBluetooth(String),
    ConnectWifiPeer(String),
    ForgetTrustedDevice {
        id: String,
        transport: StoredTransport,
    },
    PushClipboardToPhone(String),
    RefreshStatus,
    Media(MediaAction),
    QueueFileShare(Option<String>),
}

#[derive(Clone, Debug)]
enum AppEvent {
    Status(String),
    Devices(Vec<DeviceInfo>),
    TrustedDevices(Vec<KnownDeviceRecord>),
    UpsertDevice(DeviceInfo),
    Battery(Option<u8>),
    MediaStatus(String),
    ClipboardFromPhone(String),
    Activity(String),
    Error(String),
}

#[derive(Clone)]
struct UiHandles {
    status: Label,
    battery: Label,
    media_status: Label,
    devices: ListBox,
    trusted_devices: ListBox,
    activity: ListBox,
}

#[derive(Clone)]
struct SharedState {
    preferred_wifi_peer: Option<String>,
    wifi_outbound: Option<tokio_mpsc::UnboundedSender<ServerMessage>>,
    wifi_device: Option<DeviceInfo>,
    trusted_devices: Vec<KnownDeviceRecord>,
}

impl SharedState {
    fn new() -> Self {
        Self {
            preferred_wifi_peer: None,
            wifi_outbound: None,
            wifi_device: None,
            trusted_devices: Vec::new(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMessage {
    Hello {
        device_id: String,
        device_name: String,
        version: Option<String>,
        capabilities: Vec<String>,
    },
    BatteryStatus {
        device_id: String,
        percent: u8,
    },
    MediaStatus {
        device_id: String,
        title: String,
        artist: Option<String>,
        is_playing: bool,
    },
    Notification {
        device_id: String,
        title: String,
        body: String,
    },
    FileOffer {
        device_id: String,
        file_name: String,
        size_bytes: u64,
    },
    ClipboardSync {
        device_id: String,
        text: String,
    },
    Pong,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ServerMessage {
    HelloAck {
        server: String,
        session_id: String,
        require_bluetooth_pairing: bool,
    },
    MediaControl {
        action: String,
    },
    FileShareRequest {
        file_name: String,
        size_bytes: u64,
    },
    ClipboardPush {
        text: String,
    },
    Ping,
    Ack {
        message: String,
    },
    Error {
        message: String,
    },
}

fn main() {
    let app = Application::builder()
        .application_id("com.yourname.PhoneLink")
        .build();

    app.connect_activate(build_ui);
    app.run();
}

fn build_ui(app: &Application) {
    let (command_tx, command_rx) = mpsc::channel::<AppCommand>();
    let (event_tx, event_rx) = mpsc::channel::<AppEvent>();
    start_background_worker(command_rx, event_tx);

    apply_styles();

    let content = Box::new(Orientation::Vertical, 0);

    let header = HeaderBar::new();
    let title = Label::new(Some("Ubuntu Phone Link"));
    title.add_css_class("title-3");
    header.set_title_widget(Some(&title));

    let profile_button = MenuButton::new();
    profile_button.set_label("Krish");
    profile_button.add_css_class("pill");

    let profile_popover = Popover::new();
    let profile_box = Box::new(Orientation::Vertical, 6);
    profile_box.set_margin_top(10);
    profile_box.set_margin_bottom(10);
    profile_box.set_margin_start(10);
    profile_box.set_margin_end(10);
    profile_box.append(&Label::new(Some("Profile: Krish")));
    profile_box.append(&Label::new(Some("Mode: Personal")));
    profile_box.append(&Label::new(Some("Connection: Auto scan every 20s")));
    let profile_hint = Label::new(Some("Tip: Keep Android companion running for instant discovery."));
    profile_hint.set_wrap(true);
    profile_box.append(&profile_hint);
    profile_popover.set_child(Some(&profile_box));
    profile_button.set_popover(Some(&profile_popover));
    header.pack_end(&profile_button);

    let menu_button = MenuButton::new();
    menu_button.set_label("Menu");
    let menu_popover = Popover::new();
    let menu_box = Box::new(Orientation::Vertical, 6);
    menu_box.set_margin_top(10);
    menu_box.set_margin_bottom(10);
    menu_box.set_margin_start(10);
    menu_box.set_margin_end(10);
    menu_box.append(&Label::new(Some("• Devices")));
    menu_box.append(&Label::new(Some("• Share")));
    menu_box.append(&Label::new(Some("• Activity")));
    menu_box.append(&Label::new(Some("• Settings")));
    menu_popover.set_child(Some(&menu_box));
    menu_button.set_popover(Some(&menu_popover));
    header.pack_end(&menu_button);

    content.append(&header);

    let body = Box::new(Orientation::Vertical, 12);
    body.set_margin_top(16);
    body.set_margin_bottom(16);
    body.set_margin_start(16);
    body.set_margin_end(16);

    let status = Label::new(Some("Status: Service starting"));
    status.set_halign(Align::Start);
    status.add_css_class("title-4");
    body.append(&status);

    let battery = Label::new(Some("Phone battery: --"));
    battery.set_halign(Align::Start);
    battery.add_css_class("dim-label");
    body.append(&battery);

    let stack_switcher = StackSwitcher::new();
    let stack = Stack::new();
    stack_switcher.set_stack(Some(&stack));
    body.append(&stack_switcher);

    let devices_page = Box::new(Orientation::Vertical, 12);

    let paired_devices_frame = Frame::new(Some("Paired Devices"));
    let paired_devices = ListBox::new();
    paired_devices.set_selection_mode(SelectionMode::None);
    append_activity_row(
        &paired_devices,
        "No devices loaded yet. Click 'Scan + Pair (Bluetooth)'.",
    );

    let devices_scroll = ScrolledWindow::new();
    devices_scroll.set_min_content_height(280);
    devices_scroll.set_child(Some(&paired_devices));
    paired_devices_frame.set_child(Some(&devices_scroll));
    devices_page.append(&paired_devices_frame);

    devices_page.append(&Separator::new(Orientation::Horizontal));

    let quick_actions = Box::new(Orientation::Horizontal, 8);
    let scan_pair_btn = Button::with_label("Scan + Pair (Bluetooth)");
    let refresh_btn = Button::with_label("Refresh Status");
    let push_clipboard_btn = Button::with_label("Send Ubuntu Clipboard");
    let send_file_btn = Button::with_label("Queue Sample File Share");
    quick_actions.append(&scan_pair_btn);
    quick_actions.append(&refresh_btn);
    quick_actions.append(&push_clipboard_btn);
    quick_actions.append(&send_file_btn);
    devices_page.append(&quick_actions);

    let wifi_row = Box::new(Orientation::Horizontal, 8);
    let wifi_peer = Entry::new();
    wifi_peer.set_placeholder_text(Some("Android peer id or IP (same network)"));
    let wifi_connect_btn = Button::with_label("Arm Wi-Fi Pairing");
    wifi_row.append(&wifi_peer);
    wifi_row.append(&wifi_connect_btn);
    devices_page.append(&wifi_row);

    let share_page = Box::new(Orientation::Vertical, 12);
    let drag_drop_frame = Frame::new(Some("Drag & Drop File Share"));
    let drop_zone = Box::new(Orientation::Vertical, 8);
    drop_zone.set_margin_top(24);
    drop_zone.set_margin_bottom(24);
    drop_zone.set_margin_start(24);
    drop_zone.set_margin_end(24);
    let drop_title = Label::new(Some("Drop file here to send to connected phone"));
    drop_title.add_css_class("title-5");
    let drop_hint = Label::new(Some("Supports local files dragged from file manager."));
    drop_hint.add_css_class("dim-label");
    drop_zone.append(&drop_title);
    drop_zone.append(&drop_hint);
    drag_drop_frame.set_child(Some(&drop_zone));
    share_page.append(&drag_drop_frame);

    let activity_page = Box::new(Orientation::Vertical, 12);
    let activity_frame = Frame::new(Some("Recent Activity"));
    let activity = ListBox::new();
    activity.set_selection_mode(SelectionMode::None);
    append_activity_row(&activity, "Background worker initialized");
    let activity_scroll = ScrolledWindow::new();
    activity_scroll.set_min_content_height(300);
    activity_scroll.set_child(Some(&activity));
    activity_frame.set_child(Some(&activity_scroll));
    activity_page.append(&activity_frame);

    let settings_page = Box::new(Orientation::Vertical, 12);

    let trusted_frame = Frame::new(Some("Trusted Devices"));
    let trusted_devices_list = ListBox::new();
    trusted_devices_list.set_selection_mode(SelectionMode::None);
    append_activity_row(&trusted_devices_list, "No trusted devices yet");
    let trusted_scroll = ScrolledWindow::new();
    trusted_scroll.set_min_content_height(180);
    trusted_scroll.set_child(Some(&trusted_devices_list));
    trusted_frame.set_child(Some(&trusted_scroll));
    settings_page.append(&trusted_frame);

    let capability_frame = Frame::new(Some("Capabilities"));
    let capability_box = Box::new(Orientation::Vertical, 6);
    let notifications_toggle = CheckButton::with_label("Mirror notifications");
    notifications_toggle.set_active(true);
    let clipboard_toggle = CheckButton::with_label("Sync clipboard");
    let background_toggle = CheckButton::with_label("Low-memory background mode");
    background_toggle.set_active(true);
    capability_box.append(&notifications_toggle);
    capability_box.append(&clipboard_toggle);
    capability_box.append(&background_toggle);
    capability_frame.set_child(Some(&capability_box));
    settings_page.append(&capability_frame);

    let media_frame = Frame::new(Some("Media Controls"));
    let media_box = Box::new(Orientation::Vertical, 8);
    let media_status = Label::new(Some("Media: idle"));
    media_status.set_halign(Align::Start);
    let media_controls = Box::new(Orientation::Horizontal, 8);
    let prev_btn = Button::with_label("Previous");
    let play_pause_btn = Button::with_label("Play/Pause");
    let next_btn = Button::with_label("Next");
    media_controls.append(&prev_btn);
    media_controls.append(&play_pause_btn);
    media_controls.append(&next_btn);
    media_box.append(&media_status);
    media_box.append(&media_controls);
    media_frame.set_child(Some(&media_box));
    settings_page.append(&media_frame);

    stack.add_titled(&devices_page, Some("devices"), "Devices");
    stack.add_titled(&share_page, Some("share"), "Share");
    stack.add_titled(&activity_page, Some("activity"), "Activity");
    stack.add_titled(&settings_page, Some("settings"), "Settings");

    content.append(&body);

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Ubuntu Phone Link")
        .default_width(660)
        .default_height(740)
        .content(&content)
        .build();

    let ui = UiHandles {
        status: status.clone(),
        battery: battery.clone(),
        media_status: media_status.clone(),
        devices: paired_devices.clone(),
        trusted_devices: trusted_devices_list.clone(),
        activity: activity.clone(),
    };

    let known_devices: Rc<RefCell<Vec<DeviceInfo>>> = Rc::new(RefCell::new(Vec::new()));

    {
        let command_tx = command_tx.clone();
        let drop_target = DropTarget::new(String::static_type(), gtk::gdk::DragAction::COPY);
        drop_target.connect_drop(move |_, value, _, _| {
            if let Ok(text) = value.get::<String>() {
                let candidate = text
                    .lines()
                    .find(|line| line.starts_with("file://"))
                    .map(|line| line.trim().trim_start_matches("file://").to_string())
                    .or_else(|| {
                        if text.starts_with("file://") {
                            Some(text.trim().trim_start_matches("file://").to_string())
                        } else {
                            None
                        }
                    });
                let _ = command_tx.send(AppCommand::QueueFileShare(candidate));
                return true;
            }
            false
        });
        drop_zone.add_controller(drop_target);
    }

    {
        let command_tx = command_tx.clone();
        scan_pair_btn.connect_clicked(move |_| {
            let _ = command_tx.send(AppCommand::ScanBluetooth);
        });
    }

    {
        let command_tx = command_tx.clone();
        refresh_btn.connect_clicked(move |_| {
            let _ = command_tx.send(AppCommand::RefreshStatus);
        });
    }

    {
        let command_tx = command_tx.clone();
        send_file_btn.connect_clicked(move |_| {
            let _ = command_tx.send(AppCommand::QueueFileShare(None));
        });
    }

    {
        let command_tx = command_tx.clone();
        push_clipboard_btn.connect_clicked(move |_| {
            if let Some(display) = gtk::gdk::Display::default() {
                let clipboard = display.clipboard();
                let command_tx = command_tx.clone();
                clipboard.read_text_async(None::<&gtk::gio::Cancellable>, move |result| {
                    let payload = match result {
                        Ok(Some(text)) => text.to_string(),
                        Ok(None) => String::new(),
                        Err(_) => String::new(),
                    };
                    let _ = command_tx.send(AppCommand::PushClipboardToPhone(payload));
                });
            } else {
                let _ = command_tx.send(AppCommand::PushClipboardToPhone(String::new()));
            }
        });
    }

    {
        let command_tx = command_tx.clone();
        wifi_connect_btn.connect_clicked(move |_| {
            let peer = wifi_peer.text().to_string();
            let _ = command_tx.send(AppCommand::ConnectWifiPeer(peer));
        });
    }

    {
        let command_tx = command_tx.clone();
        prev_btn.connect_clicked(move |_| {
            let _ = command_tx.send(AppCommand::Media(MediaAction::Previous));
        });
    }

    {
        let command_tx = command_tx.clone();
        play_pause_btn.connect_clicked(move |_| {
            let _ = command_tx.send(AppCommand::Media(MediaAction::PlayPause));
        });
    }

    {
        let command_tx = command_tx.clone();
        next_btn.connect_clicked(move |_| {
            let _ = command_tx.send(AppCommand::Media(MediaAction::Next));
        });
    }

    {
        let ui = ui.clone();
        let known_devices = known_devices.clone();
        let command_tx = command_tx.clone();
        gtk::glib::timeout_add_local(Duration::from_millis(250), move || {
            while let Ok(event) = event_rx.try_recv() {
                handle_event(event, &ui, &known_devices, &command_tx);
            }
            ControlFlow::Continue
        });
    }

    let _ = command_tx.send(AppCommand::ScanBluetooth);

    {
        let command_tx = command_tx.clone();
        gtk::glib::timeout_add_local(Duration::from_secs(20), move || {
            let _ = command_tx.send(AppCommand::ScanBluetooth);
            ControlFlow::Continue
        });
    }

    window.present();
}

fn start_background_worker(command_rx: Receiver<AppCommand>, event_tx: Sender<AppEvent>) {
    let shared = Arc::new(Mutex::new(SharedState::new()));

    let trusted_devices = load_known_devices();
    if let Ok(mut state) = shared.lock() {
        state.trusted_devices = trusted_devices.clone();
        if let Some(wifi_record) = trusted_devices
            .iter()
            .find(|record| record.transport == StoredTransport::Wifi)
        {
            state.preferred_wifi_peer = Some(wifi_record.id.clone());
        }
    }

    if trusted_devices.is_empty() {
        let _ = event_tx.send(AppEvent::Activity(
            "No trusted devices yet. Pair once and they will be remembered.".to_string(),
        ));
    } else {
        let _ = event_tx.send(AppEvent::Activity(format!(
            "Loaded {} trusted device(s) from previous sessions",
            trusted_devices.len()
        )));
    }
    let _ = event_tx.send(AppEvent::TrustedDevices(trusted_devices));

    start_wifi_server(event_tx.clone(), shared.clone());

    thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                let _ = event_tx.send(AppEvent::Error(format!(
                    "Failed to initialize runtime: {error}"
                )));
                return;
            }
        };

        let _ = event_tx.send(AppEvent::Status(
            format!(
                "Service ready. Bluetooth pairing enabled, Wi-Fi server listening on {WIFI_LISTEN_ADDR}"
            ),
        ));

        let mut cached_devices: Vec<DeviceInfo> = Vec::new();

        loop {
            let command = match command_rx.recv_timeout(Duration::from_millis(500)) {
                Ok(command) => command,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            };

            match command {
                AppCommand::ScanBluetooth => {
                    let _ = event_tx.send(AppEvent::Status(
                        "Scanning nearby Bluetooth devices...".to_string(),
                    ));
                    match runtime.block_on(scan_bluetooth_devices()) {
                        Ok(mut devices) => {
                            let count = devices.len();

                            for device in devices.iter().filter(|device| device.paired) {
                                let updated = persist_known_device(&shared, device);
                                let _ = event_tx.send(AppEvent::TrustedDevices(updated));
                            }

                            if let Some(candidate) = pick_auto_reconnect_candidate(&shared, &devices) {
                                let _ = event_tx.send(AppEvent::Activity(format!(
                                    "Auto reconnect attempt for trusted device {}",
                                    candidate.name
                                )));
                                if runtime
                                    .block_on(pair_or_connect_bluetooth(&candidate.id))
                                    .is_ok()
                                {
                                    if let Ok(refreshed) = runtime.block_on(scan_bluetooth_devices()) {
                                        devices = refreshed;
                                    }
                                }
                            }

                            cached_devices = devices.clone();
                            let _ = event_tx.send(AppEvent::Devices(devices));
                            let _ = event_tx.send(AppEvent::Activity(format!(
                                "Bluetooth scan complete: {count} device(s) visible"
                            )));
                        }
                        Err(error) => {
                            let _ = event_tx.send(AppEvent::Error(error));
                        }
                    }
                }
                AppCommand::PairOrConnectBluetooth(device_id) => {
                    let _ = event_tx.send(AppEvent::Status(
                        "Pairing/connecting over Bluetooth...".to_string(),
                    ));
                    match runtime.block_on(pair_or_connect_bluetooth(&device_id)) {
                        Ok(_) => {
                            let _ = event_tx.send(AppEvent::Activity(format!(
                                "Bluetooth session established with {device_id}"
                            )));
                            let _ = event_tx.send(AppEvent::Status(
                                "Device connected over Bluetooth".to_string(),
                            ));
                            if let Ok(devices) = runtime.block_on(scan_bluetooth_devices()) {
                                cached_devices = devices.clone();
                                if let Some(connected_device) = devices
                                    .iter()
                                    .find(|device| {
                                        device.id == device_id && device.transport == Transport::Bluetooth
                                    })
                                    .cloned()
                                {
                                    let updated = persist_known_device(&shared, &connected_device);
                                    let _ = event_tx.send(AppEvent::TrustedDevices(updated));
                                }
                                let _ = event_tx.send(AppEvent::Devices(devices));
                            }
                        }
                        Err(error) => {
                            let _ = event_tx.send(AppEvent::Error(error));
                        }
                    }
                }
                AppCommand::ConnectWifiPeer(peer) => {
                    let trimmed = peer.trim().to_string();
                    if trimmed.is_empty() {
                        let _ = event_tx.send(AppEvent::Error(
                            "Enter Android peer id or IP before arming Wi-Fi pairing".to_string(),
                        ));
                        continue;
                    }

                    if let Ok(mut state) = shared.lock() {
                        state.preferred_wifi_peer = Some(trimmed.clone());
                    }

                    let _ = event_tx.send(AppEvent::Status(format!(
                        "Wi-Fi pairing armed for '{trimmed}'. Keep phone and Ubuntu on same network."
                    )));
                    let _ = event_tx.send(AppEvent::Activity(format!(
                        "Waiting for Android companion on {WIFI_LISTEN_ADDR}"
                    )));
                }
                AppCommand::ForgetTrustedDevice { id, transport } => {
                    let updated = remove_known_device(&shared, &id, &transport);
                    let _ = event_tx.send(AppEvent::TrustedDevices(updated));
                    let _ = event_tx.send(AppEvent::Activity(format!(
                        "Forgot trusted device {id} ({transport})"
                    )));
                }
                AppCommand::RefreshStatus => {
                    let mut battery = cached_devices
                        .iter()
                        .find(|device| device.connected)
                        .and_then(|device| device.battery);

                    if battery.is_none() {
                        if let Ok(state) = shared.lock() {
                            battery = state.wifi_device.as_ref().and_then(|d| d.battery);
                        }
                    }

                    let _ = event_tx.send(AppEvent::Battery(battery));
                    let _ = event_tx.send(AppEvent::Activity(
                        "Device status refreshed".to_string(),
                    ));
                }
                AppCommand::PushClipboardToPhone(text) => {
                    if text.trim().is_empty() {
                        let _ = event_tx.send(AppEvent::Activity(
                            "Ubuntu clipboard is empty; nothing sent".to_string(),
                        ));
                    } else {
                        send_over_wifi(
                            &shared,
                            ServerMessage::ClipboardPush { text: text.clone() },
                            &event_tx,
                        );
                        let preview = if text.len() > 40 {
                            format!("{}...", &text[..40])
                        } else {
                            text
                        };
                        let _ = event_tx.send(AppEvent::Activity(format!(
                            "Clipboard pushed to Android: {preview}"
                        )));
                    }
                }
                AppCommand::Media(action) => {
                    let action_text = action.protocol_value().to_string();
                    let _ = event_tx.send(AppEvent::Activity(format!(
                        "Media control sent: {action_text}"
                    )));
                    send_over_wifi(
                        &shared,
                        ServerMessage::MediaControl {
                            action: action_text,
                        },
                        &event_tx,
                    );
                }
                AppCommand::QueueFileShare(file_path) => {
                    let (file_name, size_bytes, display_message) = match file_path {
                        Some(path) => {
                            let path_obj = std::path::Path::new(&path);
                            let file_name = path_obj
                                .file_name()
                                .map(|name| name.to_string_lossy().to_string())
                                .filter(|name| !name.is_empty())
                                .unwrap_or_else(|| "shared_file".to_string());
                            let size_bytes = std::fs::metadata(path_obj)
                                .map(|meta| meta.len())
                                .unwrap_or(0);
                            let msg = format!("File queued from drag-and-drop: {file_name}");
                            (file_name, size_bytes, msg)
                        }
                        None => (
                            "sample.txt".to_string(),
                            1024,
                            "Sample file share request queued for Android companion".to_string(),
                        ),
                    };

                    let _ = event_tx.send(AppEvent::Activity(display_message));
                    send_over_wifi(
                        &shared,
                        ServerMessage::FileShareRequest {
                            file_name,
                            size_bytes,
                        },
                        &event_tx,
                    );
                }
            }
        }
    });
}

fn start_wifi_server(event_tx: Sender<AppEvent>, shared: Arc<Mutex<SharedState>>) {
    thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                let _ = event_tx.send(AppEvent::Error(format!(
                    "Failed to initialize Wi-Fi service runtime: {error}"
                )));
                return;
            }
        };

        runtime.block_on(async move {
            if let Err(error) = run_wifi_server(event_tx, shared).await {
                eprintln!("Wi-Fi server exited: {error}");
            }
        });
    });
}

async fn run_wifi_server(event_tx: Sender<AppEvent>, shared: Arc<Mutex<SharedState>>) -> Result<(), String> {
    let listener = TcpListener::bind(WIFI_LISTEN_ADDR)
        .await
        .map_err(|error| format!("Could not bind Wi-Fi server on {WIFI_LISTEN_ADDR}: {error}"))?;

    let _ = event_tx.send(AppEvent::Activity(format!(
        "Wi-Fi transport listening on {WIFI_LISTEN_ADDR}"
    )));

    loop {
        let (stream, peer_addr) = listener
            .accept()
            .await
            .map_err(|error| format!("Failed accepting Wi-Fi client: {error}"))?;

        let event_tx = event_tx.clone();
        let shared = shared.clone();
        tokio::spawn(async move {
            if let Err(error) = handle_wifi_client(stream, peer_addr.to_string(), event_tx.clone(), shared.clone()).await {
                let _ = event_tx.send(AppEvent::Error(error));
            }
        });
    }
}

async fn handle_wifi_client(
    stream: TcpStream,
    peer_addr: String,
    event_tx: Sender<AppEvent>,
    shared: Arc<Mutex<SharedState>>,
) -> Result<(), String> {
    let (read_half, mut write_half) = stream.into_split();
    let mut lines = BufReader::new(read_half).lines();
    let (outbound_tx, mut outbound_rx) = tokio_mpsc::unbounded_channel::<ServerMessage>();

    let writer = tokio::spawn(async move {
        while let Some(message) = outbound_rx.recv().await {
            let json = serde_json::to_string(&message).unwrap_or_else(|_| {
                "{\"type\":\"error\",\"message\":\"serialization_failed\"}".to_string()
            });
            if write_half.write_all(json.as_bytes()).await.is_err() {
                break;
            }
            if write_half.write_all(b"\n").await.is_err() {
                break;
            }
        }
    });

    let first = lines
        .next_line()
        .await
        .map_err(|error| format!("Wi-Fi read failed: {error}"))?
        .ok_or_else(|| "Wi-Fi client disconnected before hello".to_string())?;

    let hello: ClientMessage = serde_json::from_str(&first)
        .map_err(|error| format!("Invalid hello message: {error}"))?;

    let (device_id, device_name, capabilities) = match hello {
        ClientMessage::Hello {
            device_id,
            device_name,
            capabilities,
            ..
        } => (device_id, device_name, capabilities),
        _ => return Err("Expected hello message as first packet".to_string()),
    };

    if let Ok(state) = shared.lock() {
        if let Some(preferred) = &state.preferred_wifi_peer {
            let peer_matches = preferred == &device_id || preferred == &peer_addr;
            if !peer_matches {
                return Err(format!(
                    "Rejected Wi-Fi peer {device_id} from {peer_addr}; expected {preferred}"
                ));
            }
        }
    }

    let device = DeviceInfo {
        id: device_id.clone(),
        name: device_name.clone(),
        paired: true,
        connected: true,
        battery: None,
        transport: Transport::Wifi,
    };

    if let Ok(mut state) = shared.lock() {
        state.wifi_outbound = Some(outbound_tx.clone());
        state.wifi_device = Some(device.clone());
        state.preferred_wifi_peer = Some(device.id.clone());
    }
    let updated = persist_known_device(&shared, &device);
    let _ = event_tx.send(AppEvent::TrustedDevices(updated));

    let _ = outbound_tx.send(ServerMessage::HelloAck {
        server: "ubuntu-phone-link".to_string(),
        session_id: format!("session-{}", rand_suffix(&device_id)),
        require_bluetooth_pairing: false,
    });

    let _ = event_tx.send(AppEvent::UpsertDevice(device.clone()));
    let _ = event_tx.send(AppEvent::Status(format!(
        "Wi-Fi connected: {} ({peer_addr})",
        device.name
    )));
    let _ = event_tx.send(AppEvent::Activity(format!(
        "Android handshake complete. Capabilities: {}",
        if capabilities.is_empty() {
            "none".to_string()
        } else {
            capabilities.join(", ")
        }
    )));

    while let Some(line) = lines
        .next_line()
        .await
        .map_err(|error| format!("Wi-Fi read failed: {error}"))?
    {
        let parsed: ClientMessage = match serde_json::from_str(&line) {
            Ok(value) => value,
            Err(error) => {
                let _ = event_tx.send(AppEvent::Activity(format!(
                    "Ignored invalid packet from {device_name}: {error}"
                )));
                continue;
            }
        };

        match parsed {
            ClientMessage::Hello { .. } => {}
            ClientMessage::BatteryStatus { percent, .. } => {
                if let Ok(mut state) = shared.lock() {
                    if let Some(existing) = state.wifi_device.as_mut() {
                        existing.battery = Some(percent);
                    }
                }
                let _ = event_tx.send(AppEvent::Battery(Some(percent)));
                let _ = event_tx.send(AppEvent::Activity(format!(
                    "Battery update from {device_name}: {percent}%"
                )));
            }
            ClientMessage::MediaStatus {
                title,
                artist,
                is_playing,
                ..
            } => {
                let artist_segment = artist.unwrap_or_else(|| "Unknown Artist".to_string());
                let state = if is_playing { "Playing" } else { "Paused" };
                let _ = event_tx.send(AppEvent::MediaStatus(format!(
                    "{state}: {title} — {artist_segment}"
                )));
            }
            ClientMessage::Notification { title, body, .. } => {
                let _ = event_tx.send(AppEvent::Activity(format!(
                    "Notification: {title} — {body}"
                )));
            }
            ClientMessage::FileOffer {
                file_name,
                size_bytes,
                ..
            } => {
                let _ = event_tx.send(AppEvent::Activity(format!(
                    "Incoming file offer: {file_name} ({} KB)",
                    size_bytes / 1024
                )));
                let _ = outbound_tx.send(ServerMessage::Ack {
                    message: format!("file_offer_received:{file_name}"),
                });
            }
            ClientMessage::ClipboardSync { text, .. } => {
                let _ = event_tx.send(AppEvent::ClipboardFromPhone(text));
            }
            ClientMessage::Pong => {
                let _ = event_tx.send(AppEvent::Activity("Received pong from Android".to_string()));
            }
        }
    }

    if let Ok(mut state) = shared.lock() {
        state.wifi_outbound = None;
        if let Some(existing) = state.wifi_device.as_mut() {
            existing.connected = false;
            let _ = event_tx.send(AppEvent::UpsertDevice(existing.clone()));
        }
    }

    let _ = event_tx.send(AppEvent::Status(
        "Wi-Fi peer disconnected. Waiting for reconnect...".to_string(),
    ));

    writer.abort();
    Ok(())
}

fn send_over_wifi(shared: &Arc<Mutex<SharedState>>, message: ServerMessage, event_tx: &Sender<AppEvent>) {
    let outbound = match shared.lock() {
        Ok(guard) => guard.wifi_outbound.clone(),
        Err(_) => None,
    };

    match outbound {
        Some(channel) => {
            if channel.send(message).is_err() {
                let _ = event_tx.send(AppEvent::Activity(
                    "Wi-Fi channel unavailable; command not delivered".to_string(),
                ));
            }
        }
        None => {
            let _ = event_tx.send(AppEvent::Activity(
                "No active Wi-Fi Android session; command queued locally".to_string(),
            ));
        }
    }
}

fn rand_suffix(seed: &str) -> String {
    let sum = seed
        .bytes()
        .fold(0_u64, |acc, value| acc.wrapping_add(value as u64));
    format!("{:x}", sum)
}

async fn scan_bluetooth_devices() -> Result<Vec<DeviceInfo>, String> {
    let session = bluer::Session::new()
        .await
        .map_err(|error| format!("Bluetooth session failed: {error}"))?;
    let adapter = session
        .default_adapter()
        .await
        .map_err(|error| format!("No Bluetooth adapter available: {error}"))?;

    adapter
        .set_powered(true)
        .await
        .map_err(|error| format!("Cannot power Bluetooth adapter: {error}"))?;

    let _discovery = adapter
        .discover_devices()
        .await
        .map_err(|error| format!("Bluetooth discovery failed: {error}"))?;

    tokio::time::sleep(Duration::from_secs(3)).await;

    let addresses = adapter
        .device_addresses()
        .await
        .map_err(|error| format!("Cannot read Bluetooth devices: {error}"))?;

    let mut devices = Vec::new();
    for address in addresses {
        let device = match adapter.device(address) {
            Ok(device) => device,
            Err(_) => continue,
        };

        let name = match device.name().await {
            Ok(Some(name)) if !name.is_empty() => name,
            _ => device.alias().await.unwrap_or_else(|_| format!("Phone {address}")),
        };

        let paired = device.is_paired().await.unwrap_or(false);
        let connected = device.is_connected().await.unwrap_or(false);

        devices.push(DeviceInfo {
            id: address.to_string(),
            name,
            paired,
            connected,
            battery: None,
            transport: Transport::Bluetooth,
        });
    }

    devices.sort_by(|left, right| {
        right
            .connected
            .cmp(&left.connected)
            .then(right.paired.cmp(&left.paired))
            .then(left.name.cmp(&right.name))
    });

    Ok(devices)
}

async fn pair_or_connect_bluetooth(device_id: &str) -> Result<(), String> {
    let session = bluer::Session::new()
        .await
        .map_err(|error| format!("Bluetooth session failed: {error}"))?;
    let adapter = session
        .default_adapter()
        .await
        .map_err(|error| format!("No Bluetooth adapter available: {error}"))?;

    adapter
        .set_powered(true)
        .await
        .map_err(|error| format!("Cannot power Bluetooth adapter: {error}"))?;

    let address: bluer::Address = device_id
        .parse()
        .map_err(|_| format!("Invalid Bluetooth address: {device_id}"))?;

    let device = adapter
        .device(address)
        .map_err(|error| format!("Could not access device: {error}"))?;

    let is_paired = device.is_paired().await.unwrap_or(false);
    if !is_paired {
        device
            .pair()
            .await
            .map_err(|error| format!("Bluetooth pairing failed: {error}"))?;
    }

    if !device.is_connected().await.unwrap_or(false) {
        device
            .connect()
            .await
            .map_err(|error| format!("Bluetooth connect failed: {error}"))?;
    }

    Ok(())
}

fn handle_event(
    event: AppEvent,
    ui: &UiHandles,
    known_devices: &Rc<RefCell<Vec<DeviceInfo>>>,
    command_tx: &Sender<AppCommand>,
) {
    match event {
        AppEvent::Status(status) => ui.status.set_text(&format!("Status: {status}")),
        AppEvent::TrustedDevices(records) => {
            render_trusted_devices_list(&ui.trusted_devices, &records, command_tx);
        }
        AppEvent::Battery(level) => {
            let text = level
                .map(|value| format!("Phone battery: {value}%"))
                .unwrap_or_else(|| "Phone battery: --".to_string());
            ui.battery.set_text(&text);
        }
        AppEvent::MediaStatus(media) => {
            ui.media_status.set_text(&format!("Media: {media}"));
        }
        AppEvent::ClipboardFromPhone(text) => {
            if let Some(display) = gtk::gdk::Display::default() {
                display.clipboard().set_text(&text);
            }
            let preview = if text.len() > 40 {
                format!("{}...", &text[..40])
            } else {
                text
            };
            append_activity_row(&ui.activity, &format!("Clipboard received from phone: {preview}"));
        }
        AppEvent::Devices(devices) => {
            known_devices.replace(devices.clone());
            render_device_list(&ui.devices, &devices, command_tx);
        }
        AppEvent::UpsertDevice(device) => {
            let mut devices = known_devices.borrow().clone();
            upsert_device(&mut devices, device);
            known_devices.replace(devices.clone());
            render_device_list(&ui.devices, &devices, command_tx);
        }
        AppEvent::Activity(activity) => append_activity_row(&ui.activity, &activity),
        AppEvent::Error(error) => {
            ui.status.set_text(&format!("Status: {error}"));
            append_activity_row(&ui.activity, &format!("Error: {error}"));
        }
    }
}

fn upsert_device(devices: &mut Vec<DeviceInfo>, new_device: DeviceInfo) {
    if let Some(existing) = devices.iter_mut().find(|device| {
        device.id == new_device.id && device.transport == new_device.transport
    }) {
        *existing = new_device;
        return;
    }
    devices.push(new_device);
}

fn render_device_list(devices_list: &ListBox, devices: &[DeviceInfo], command_tx: &Sender<AppCommand>) {
    clear_list_box(devices_list);

    if devices.is_empty() {
        append_activity_row(devices_list, "No devices found. Make phone discoverable and rescan.");
        return;
    }

    for device in devices {
        let row = ListBoxRow::new();
        let row_container = Box::new(Orientation::Horizontal, 8);

        let battery_segment = device
            .battery
            .map(|value| format!(" • Battery {value}%"))
            .unwrap_or_default();

        let detail = format!(
            "{} • {} • {}{}{}",
            device.name,
            device.transport,
            if device.connected { "Connected" } else { "Idle" },
            if device.paired { " • Paired" } else { " • Not Paired" },
            battery_segment,
        );
        let device_label = Label::new(Some(&detail));
        device_label.set_halign(Align::Start);
        device_label.set_hexpand(true);

        let action_label = if device.transport == Transport::Bluetooth {
            if device.paired {
                "Connect"
            } else {
                "Pair"
            }
        } else {
            "Use Wi-Fi"
        };
        let action_btn = Button::with_label(action_label);

        let device_id = device.id.clone();
        let transport = device.transport.clone();
        let command_tx = command_tx.clone();
        action_btn.connect_clicked(move |_| {
            let command = match transport {
                Transport::Bluetooth => AppCommand::PairOrConnectBluetooth(device_id.clone()),
                Transport::Wifi => AppCommand::ConnectWifiPeer(device_id.clone()),
            };
            let _ = command_tx.send(command);
        });

        row_container.append(&device_label);
        row_container.append(&action_btn);
        row.set_child(Some(&row_container));
        devices_list.append(&row);
    }
}

fn render_trusted_devices_list(
    trusted_list: &ListBox,
    records: &[KnownDeviceRecord],
    command_tx: &Sender<AppCommand>,
) {
    clear_list_box(trusted_list);

    if records.is_empty() {
        append_activity_row(trusted_list, "No trusted devices yet");
        return;
    }

    for record in records {
        let row = ListBoxRow::new();
        let row_container = Box::new(Orientation::Horizontal, 8);

        let detail = format!("{} • {}", record.name, record.transport);
        let label = Label::new(Some(&detail));
        label.set_halign(Align::Start);
        label.set_hexpand(true);

        let forget_btn = Button::with_label("Forget");
        let id = record.id.clone();
        let transport = record.transport.clone();
        let command_tx = command_tx.clone();
        forget_btn.connect_clicked(move |_| {
            let _ = command_tx.send(AppCommand::ForgetTrustedDevice {
                id: id.clone(),
                transport: transport.clone(),
            });
        });

        row_container.append(&label);
        row_container.append(&forget_btn);
        row.set_child(Some(&row_container));
        trusted_list.append(&row);
    }
}

fn append_activity_row(list: &ListBox, text: &str) {
    let row = ListBoxRow::new();
    row.set_child(Some(&Label::new(Some(&format!("• {text}")))));
    list.append(&row);
    trim_list_rows(list, 50);
}

fn trim_list_rows(list: &ListBox, max_rows: usize) {
    let mut count = 0;
    let mut cursor = list.first_child();
    while let Some(child) = cursor {
        count += 1;
        cursor = child.next_sibling();
    }

    while count > max_rows {
        if let Some(first) = list.first_child() {
            list.remove(&first);
            count -= 1;
        } else {
            break;
        }
    }
}

fn clear_list_box(list: &ListBox) {
    while let Some(child) = list.first_child() {
        list.remove(&child);
    }
}

fn transport_to_stored(transport: &Transport) -> StoredTransport {
    match transport {
        Transport::Bluetooth => StoredTransport::Bluetooth,
        Transport::Wifi => StoredTransport::Wifi,
    }
}

fn known_devices_dir() -> PathBuf {
    if let Ok(xdg_config) = std::env::var("XDG_CONFIG_HOME") {
        return PathBuf::from(xdg_config).join("ubuntu-phone-link");
    }

    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".config").join("ubuntu-phone-link");
    }

    PathBuf::from(".").join(".phone-link")
}

fn known_devices_path() -> PathBuf {
    known_devices_dir().join(KNOWN_DEVICES_FILE)
}

fn load_known_devices() -> Vec<KnownDeviceRecord> {
    let path = known_devices_path();
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(_) => return Vec::new(),
    };

    serde_json::from_str::<Vec<KnownDeviceRecord>>(&raw).unwrap_or_default()
}

fn save_known_devices(records: &[KnownDeviceRecord]) {
    let dir = known_devices_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }

    let path = known_devices_path();
    let payload = match serde_json::to_string_pretty(records) {
        Ok(payload) => payload,
        Err(_) => return,
    };

    let _ = fs::write(path, payload);
}

fn persist_known_device(shared: &Arc<Mutex<SharedState>>, device: &DeviceInfo) -> Vec<KnownDeviceRecord> {
    let mut snapshot: Option<Vec<KnownDeviceRecord>> = None;

    if let Ok(mut state) = shared.lock() {
        let record = KnownDeviceRecord {
            id: device.id.clone(),
            name: device.name.clone(),
            transport: transport_to_stored(&device.transport),
        };

        if let Some(existing) = state.trusted_devices.iter_mut().find(|entry| {
            entry.id == record.id && entry.transport == record.transport
        }) {
            *existing = record;
        } else {
            state.trusted_devices.push(record);
        }

        snapshot = Some(state.trusted_devices.clone());
    }

    if let Some(records) = snapshot {
        save_known_devices(&records);
        return records;
    }

    Vec::new()
}

fn remove_known_device(
    shared: &Arc<Mutex<SharedState>>,
    id: &str,
    transport: &StoredTransport,
) -> Vec<KnownDeviceRecord> {
    let mut snapshot: Option<Vec<KnownDeviceRecord>> = None;

    if let Ok(mut state) = shared.lock() {
        state
            .trusted_devices
            .retain(|entry| !(entry.id == id && entry.transport == *transport));

        if state
            .preferred_wifi_peer
            .as_ref()
            .is_some_and(|peer| peer == id && *transport == StoredTransport::Wifi)
        {
            state.preferred_wifi_peer = state
                .trusted_devices
                .iter()
                .find(|entry| entry.transport == StoredTransport::Wifi)
                .map(|entry| entry.id.clone());
        }

        snapshot = Some(state.trusted_devices.clone());
    }

    if let Some(records) = snapshot {
        save_known_devices(&records);
        return records;
    }

    Vec::new()
}

fn pick_auto_reconnect_candidate(
    shared: &Arc<Mutex<SharedState>>,
    scanned_devices: &[DeviceInfo],
) -> Option<DeviceInfo> {
    let trusted_ids: Vec<String> = match shared.lock() {
        Ok(state) => state
            .trusted_devices
            .iter()
            .filter(|record| record.transport == StoredTransport::Bluetooth)
            .map(|record| record.id.clone())
            .collect(),
        Err(_) => Vec::new(),
    };

    scanned_devices
        .iter()
        .find(|device| {
            device.transport == Transport::Bluetooth
                && device.paired
                && !device.connected
                && trusted_ids.iter().any(|trusted| trusted == &device.id)
        })
        .cloned()
}

fn apply_styles() {
    let css = r#"
    .dim-label {
        opacity: 0.8;
    }

    .pill {
        padding-left: 10px;
        padding-right: 10px;
    }

    frame > label {
        font-weight: 600;
    }
    "#;

    let provider = CssProvider::new();
    provider.load_from_data(css);

    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}