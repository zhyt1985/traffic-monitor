mod daemon_ctl;
mod db;
mod settings;

use daemon_ctl::{DaemonStatus, StartDaemonRequest};
use db::{AlertItem, QueryRequest, QueryResponse};
use settings::AppSettings;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    Emitter, Manager, WindowEvent,
};

const TRAY_ID: &str = "tm-main-tray";

const TRAY_MODES: &[(&str, &str)] = &[
    ("vpn_quota", "VPN 套餐消耗"),
    ("total_traffic", "应用总流量"),
    ("vpn_and_total", "套餐 + 总流量"),
    ("realtime_rate", "实时网速 (↓/↑)"),
    ("top_app", "Top 消耗应用"),
    ("direct_traffic", "直连流量 (DIRECT)"),
    ("icon_only", "仅显示图标"),
];

struct TrayModeMenuState {
    items: Mutex<Vec<(String, CheckMenuItem<tauri::Wry>)>>,
}

impl TrayModeMenuState {
    fn sync_checked(&self, active_mode: &str) {
        if let Ok(guard) = self.items.lock() {
            for (mode, item) in guard.iter() {
                let _ = item.set_checked(mode == active_mode);
            }
        }
    }
}

#[tauri::command]
fn get_default_db_path() -> String {
    let live = PathBuf::from(daemon_ctl::default_live_db_path());
    if live.exists() {
        return live.to_string_lossy().into_owned();
    }
    let candidates = [
        PathBuf::from("../daemon/traffic.db"),
        PathBuf::from("../daemon/test.db"),
        PathBuf::from("../../daemon/traffic.db"),
        PathBuf::from("../../daemon/test.db"),
    ];
    for c in &candidates {
        if c.exists() {
            if let Ok(abs) = std::fs::canonicalize(c) {
                return abs.to_string_lossy().into_owned();
            }
            return c.to_string_lossy().into_owned();
        }
    }
    daemon_ctl::default_live_db_path()
}

#[tauri::command]
fn get_daemon_status(db_path: String) -> DaemonStatus {
    daemon_ctl::get_status(&db_path)
}

#[tauri::command]
fn start_daemon(req: StartDaemonRequest) -> Result<DaemonStatus, String> {
    daemon_ctl::start_daemon(&req)
}

#[tauri::command]
fn stop_daemon(db_path: String) -> Result<DaemonStatus, String> {
    daemon_ctl::stop_daemon(&db_path)
}

#[tauri::command]
fn enable_touchid(db_path: String) -> Result<DaemonStatus, String> {
    daemon_ctl::enable_touchid(&db_path)
}

#[tauri::command]
fn disable_touchid(db_path: String) -> Result<DaemonStatus, String> {
    daemon_ctl::disable_touchid(&db_path)
}

#[tauri::command]
fn get_settings() -> AppSettings {
    settings::load_settings()
}

#[tauri::command]
fn save_settings(app: tauri::AppHandle, cfg: AppSettings) -> Result<AppSettings, String> {
    let saved = settings::save_settings(&cfg)?;
    if let Some(state) = app.try_state::<TrayModeMenuState>() {
        let effective_mode = if saved.show_tray_title {
            saved.tray_display_mode.as_str()
        } else {
            "icon_only"
        };
        state.sync_checked(effective_mode);
    }
    Ok(saved)
}

#[tauri::command]
fn update_tray_title(app: tauri::AppHandle, title: String) -> Result<(), String> {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let opt = if title.trim().is_empty() {
            None
        } else {
            Some(title)
        };
        tray.set_title(opt)
            .map_err(|e| format!("更新菜单栏状态失败: {}", e))?;
    }
    Ok(())
}

#[tauri::command]
fn export_csv(filename: String, content: String) -> Result<String, String> {
    let safe_name: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let final_name = if safe_name.ends_with(".csv") {
        safe_name
    } else {
        format!("{}.csv", safe_name)
    };

    let dir = std::env::var("HOME")
        .map(|h| PathBuf::from(h).join("Downloads"))
        .unwrap_or_else(|_| daemon_ctl::user_data_dir());
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(&final_name);

    let mut bytes = Vec::with_capacity(content.len() + 3);
    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    bytes.extend_from_slice(content.as_bytes());
    std::fs::write(&path, bytes).map_err(|e| format!("导出 CSV 失败: {}", e))?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
fn query_traffic(req: QueryRequest) -> Result<QueryResponse, String> {
    db::query_sqlite(&req)
}

#[tauri::command]
fn seed_demo_data(db_path: String) -> Result<String, String> {
    let target = if db_path.trim().is_empty()
        || db_path.contains("src-tauri")
        || db_path == "demo.db"
    {
        daemon_ctl::default_demo_db_path()
    } else {
        db_path
    };
    db::seed_demo_db(&target)
}

#[tauri::command]
fn list_alerts(
    db_path: String,
    only_unacked: bool,
    limit: Option<usize>,
) -> Result<Vec<AlertItem>, String> {
    db::list_alerts_sqlite(&db_path, only_unacked, limit.unwrap_or(50))
}

#[tauri::command]
fn ack_alert(db_path: String, alert_id: i64) -> Result<(), String> {
    db::ack_alert_sqlite(&db_path, alert_id)
}

#[tauri::command]
fn ack_all_alerts(db_path: String) -> Result<(), String> {
    db::ack_all_alerts_sqlite(&db_path)
}

#[tauri::command]
fn send_native_notification(title: String, body: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let safe_title = title.replace('\\', "\\\\").replace('"', "\\\"");
        let safe_body = body.replace('\\', "\\\\").replace('"', "\\\"");
        let script = format!(
            "display notification \"{}\" with title \"{}\"",
            safe_body, safe_title
        );
        std::process::Command::new("osascript")
            .args(["-e", &script])
            .status()
            .map_err(|e| format!("调用 macOS 通知失败: {}", e))?;
        Ok(())
    }
    #[cfg(target_os = "windows")]
    {
        let safe_title = title.replace('\'', "''");
        let safe_body = body.replace('\'', "''");
        let ps = format!(
            "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; \
             $template = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); \
             $texts = $template.GetElementsByTagName('text'); \
             $texts.Item(0).AppendChild($template.CreateTextNode('{}')) > $null; \
             $texts.Item(1).AppendChild($template.CreateTextNode('{}')) > $null; \
             $toast = [Windows.UI.Notifications.ToastNotification]::new($template); \
             [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Traffic Monitor').Show($toast);",
            safe_title, safe_body
        );
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", &ps])
            .status()
            .map_err(|e| format!("调用 Windows Toast 通知失败: {}", e))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let _ = (title, body);
        Ok(())
    }
}

#[cfg(target_os = "macos")]
const APP_ICON_PNG: &[u8] = include_bytes!("../icons/icon.png");

#[cfg(target_os = "macos")]
extern "C" {
    fn tm_restore_dock_icon(png_bytes: *const u8, len: std::os::raw::c_int);
}

fn show_main_window(app: &tauri::AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
        unsafe {
            tm_restore_dock_icon(APP_ICON_PNG.as_ptr(), APP_ICON_PNG.len() as std::os::raw::c_int);
        }
    }
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let init_cfg = settings::load_settings();
            let active_mode = if init_cfg.show_tray_title {
                init_cfg.tray_display_mode.as_str()
            } else {
                "icon_only"
            };

            let show_item =
                MenuItem::with_id(app, "show", "打开 Traffic Monitor", true, None::<&str>)?;

            let mut mode_items: Vec<(String, CheckMenuItem<tauri::Wry>)> = Vec::new();
            for (mode_id, label) in TRAY_MODES {
                let item_id = format!("tray_mode:{}", mode_id);
                let checked = *mode_id == active_mode;
                let item =
                    CheckMenuItem::with_id(app, &item_id, *label, true, checked, None::<&str>)?;
                mode_items.push(((*mode_id).to_string(), item));
            }

            let mode_refs: Vec<&dyn tauri::menu::IsMenuItem<tauri::Wry>> = mode_items
                .iter()
                .map(|(_, item)| item as &dyn tauri::menu::IsMenuItem<tauri::Wry>)
                .collect();
            let display_submenu =
                Submenu::with_items(app, "菜单栏显示", true, &mode_refs)?;

            app.manage(TrayModeMenuState {
                items: Mutex::new(mode_items),
            });

            let sep = PredefinedMenuItem::separator(app)?;
            let quit_item = MenuItem::with_id(app, "quit", "彻底退出", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &display_submenu, &sep, &quit_item])?;

            let mut builder = TrayIconBuilder::with_id(TRAY_ID)
                .menu(&menu)
                .tooltip("Traffic Monitor — 本机网络流量监控")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| {
                    let id = event.id.as_ref();
                    if id == "show" {
                        show_main_window(app);
                    } else if id == "quit" {
                        app.exit(0);
                    } else if let Some(mode) = id.strip_prefix("tray_mode:") {
                        let mut cfg = settings::load_settings();
                        cfg.tray_display_mode = mode.to_string();
                        cfg.show_tray_title = mode != "icon_only";
                        if let Ok(saved) = settings::save_settings(&cfg) {
                            if let Some(state) = app.try_state::<TrayModeMenuState>() {
                                state.sync_checked(mode);
                            }
                            if mode == "icon_only" {
                                if let Some(tray) = app.tray_by_id(TRAY_ID) {
                                    let _ = tray.set_title(None::<String>);
                                }
                            }
                            let _ = app.emit("tray-settings-changed", &saved);
                        }
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                builder = builder.icon(icon.clone());
            }
            let _ = builder.build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let cfg = settings::load_settings();
                if cfg.minimize_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                    #[cfg(target_os = "macos")]
                    if cfg.hide_dock_on_close {
                        let _ = window
                            .app_handle()
                            .set_activation_policy(tauri::ActivationPolicy::Accessory);
                    }
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_default_db_path,
            get_daemon_status,
            start_daemon,
            stop_daemon,
            enable_touchid,
            disable_touchid,
            get_settings,
            save_settings,
            update_tray_title,
            export_csv,
            query_traffic,
            seed_demo_data,
            list_alerts,
            ack_alert,
            ack_all_alerts,
            send_native_notification
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
