use crate::daemon_ctl::user_data_dir;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub mihomo_api: String,
    pub mihomo_secret: String,
    pub proxy_port: Option<u16>,
    pub app_threshold_mb: u64,
    pub idle_threshold_mb: u64,
    pub whitelist_apps: String,
    pub minimize_to_tray: bool,
    pub hide_dock_on_close: bool,
    pub show_tray_title: bool,
    pub tray_display_mode: String,
    pub tray_window: String,
    pub launch_at_login: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            mihomo_api: String::new(),
            mihomo_secret: String::new(),
            proxy_port: None,
            app_threshold_mb: 50,
            idle_threshold_mb: 10,
            whitelist_apps: String::new(),
            minimize_to_tray: true,
            hide_dock_on_close: true,
            show_tray_title: true,
            tray_display_mode: "vpn_quota".to_string(),
            tray_window: "today".to_string(),
            launch_at_login: false,
        }
    }
}

fn settings_file_path() -> PathBuf {
    user_data_dir().join("settings.json")
}

pub fn load_settings() -> AppSettings {
    let path = settings_file_path();
    let mut cfg = fs::read_to_string(&path)
        .ok()
        .and_then(|txt| serde_json::from_str::<AppSettings>(&txt).ok())
        .unwrap_or_default();
    cfg.launch_at_login = is_launch_at_login_enabled();
    cfg
}

pub fn save_settings(cfg: &AppSettings) -> Result<AppSettings, String> {
    let path = settings_file_path();
    let body = serde_json::to_string_pretty(cfg)
        .map_err(|e| format!("序列化配置失败: {}", e))?;
    fs::write(&path, body).map_err(|e| format!("写入配置文件失败: {}", e))?;

    apply_launch_at_login(cfg.launch_at_login)?;
    Ok(load_settings())
}

#[cfg(target_os = "macos")]
fn launch_agent_plist_path() -> Option<PathBuf> {
    std::env::var("HOME")
        .ok()
        .map(|h| PathBuf::from(h).join("Library/LaunchAgents/com.trafficmonitor.desktop.plist"))
}

#[cfg(target_os = "macos")]
fn is_launch_at_login_enabled() -> bool {
    launch_agent_plist_path()
        .map(|p| p.exists())
        .unwrap_or(false)
}

#[cfg(not(target_os = "macos"))]
fn is_launch_at_login_enabled() -> bool {
    false
}

#[cfg(target_os = "macos")]
fn apply_launch_at_login(enable: bool) -> Result<(), String> {
    let Some(plist_path) = launch_agent_plist_path() else {
        return Err("无法确定当前用户 HOME 目录".to_string());
    };
    if !enable {
        if plist_path.exists() {
            let _ = fs::remove_file(&plist_path);
        }
        return Ok(());
    }

    let exe = std::env::current_exe()
        .map_err(|e| format!("获取当前程序路径失败: {}", e))?
        .to_string_lossy()
        .into_owned();

    if let Some(parent) = plist_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建 LaunchAgents 目录失败: {}", e))?;
    }

    let xml_escaped = exe
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");

    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.trafficmonitor.desktop</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <false/>
</dict>
</plist>
"#,
        exe = xml_escaped
    );

    fs::write(&plist_path, plist).map_err(|e| format!("写入开机自启配置失败: {}", e))?;
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn apply_launch_at_login(_enable: bool) -> Result<(), String> {
    Ok(())
}
