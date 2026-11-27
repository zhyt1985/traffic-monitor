use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::UNIX_EPOCH;

const PID_FILE: &str = "/tmp/traffic-monitor-daemon.pid";
const LOG_FILE: &str = "/tmp/traffic-monitor-daemon.log";
const HELPER_BIN: &str = "/usr/local/libexec/traffic-monitor-ctl";
const SUDOERS_FILE: &str = "/etc/sudoers.d/traffic-monitor";

#[cfg(target_os = "macos")]
extern "C" {
    fn tm_touchid_available() -> std::os::raw::c_int;
    fn tm_touchid_authenticate(
        reason_utf8: *const std::os::raw::c_char,
        err_buf: *mut std::os::raw::c_char,
        err_buf_len: std::os::raw::c_int,
    ) -> std::os::raw::c_int;
}

#[derive(Debug, Clone, Deserialize)]
pub struct StartDaemonRequest {
    pub db_path: String,
    pub iface: Option<String>,
    pub proxy_port: Option<u16>,
    pub app_threshold_mb: Option<u64>,
    pub idle_threshold_mb: Option<u64>,
    pub whitelist_apps: Option<String>,
    pub mihomo_api: Option<String>,
    pub mihomo_secret: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DaemonStatus {
    pub running: bool,
    pub pid: Option<u32>,
    pub cpu_percent: Option<f32>,
    pub mem_mb: Option<f32>,
    pub uptime_str: Option<String>,
    pub binary_path: String,
    pub binary_exists: bool,
    pub db_path: String,
    pub db_size_bytes: u64,
    pub last_modified_ts: Option<i64>,
    pub recent_logs: Vec<String>,
    pub touchid_available: bool,
    pub touchid_enabled: bool,
}

#[cfg(target_os = "macos")]
fn is_touchid_available() -> bool {
    unsafe { tm_touchid_available() == 1 }
}

#[cfg(not(target_os = "macos"))]
fn is_touchid_available() -> bool {
    false
}

#[cfg(target_os = "macos")]
fn is_touchid_enabled() -> bool {
    if !Path::new(HELPER_BIN).exists() {
        return false;
    }
    Command::new("sudo")
        .args(["-n", "-l", HELPER_BIN])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(not(target_os = "macos"))]
fn is_touchid_enabled() -> bool {
    false
}

#[cfg(target_os = "macos")]
fn authenticate_touchid(reason: &str) -> Result<(), String> {
    use std::ffi::{CStr, CString};
    let c_reason = CString::new(reason).unwrap_or_else(|_| CString::new("Authenticate").unwrap());
    let mut err_buf = [0 as std::os::raw::c_char; 512];
    let ok = unsafe {
        tm_touchid_authenticate(
            c_reason.as_ptr(),
            err_buf.as_mut_ptr(),
            err_buf.len() as std::os::raw::c_int,
        )
    };
    if ok == 1 {
        Ok(())
    } else {
        let msg = unsafe { CStr::from_ptr(err_buf.as_ptr()) }
            .to_string_lossy()
            .trim()
            .to_string();
        Err(if msg.is_empty() {
            "指纹验证已取消或失败".to_string()
        } else {
            format!("指纹验证未通过: {}", msg)
        })
    }
}

pub fn locate_daemon_binary() -> (String, bool) {
    let mut candidates = vec![
        PathBuf::from("../daemon/target/release/traffic-monitor-daemon"),
        PathBuf::from("../../daemon/target/release/traffic-monitor-daemon"),
        PathBuf::from("../daemon/target/debug/traffic-monitor-daemon"),
        PathBuf::from("../../daemon/target/debug/traffic-monitor-daemon"),
    ];

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("traffic-monitor-daemon"));
            candidates.push(dir.join("../Resources/traffic-monitor-daemon"));
            candidates.push(dir.join("../Resources/resources/traffic-monitor-daemon"));
        }
    }

    for c in &candidates {
        if c.exists() {
            if let Ok(abs) = fs::canonicalize(c) {
                return (abs.to_string_lossy().into_owned(), true);
            }
            return (c.to_string_lossy().into_owned(), true);
        }
    }

    ("../daemon/target/release/traffic-monitor-daemon".to_string(), false)
}

pub fn user_data_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME") {
        let dir = PathBuf::from(home).join(".traffic-monitor");
        let _ = fs::create_dir_all(&dir);
        return dir;
    }
    PathBuf::from("/tmp/traffic-monitor")
}

pub fn default_live_db_path() -> String {
    user_data_dir()
        .join("traffic.db")
        .to_string_lossy()
        .into_owned()
}

pub fn default_demo_db_path() -> String {
    user_data_dir()
        .join("demo.db")
        .to_string_lossy()
        .into_owned()
}

fn find_running_pid() -> Option<u32> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(text) = fs::read_to_string(PID_FILE) {
            if let Ok(pid) = text.trim().parse::<u32>() {
                if let Ok(out) = Command::new("ps")
                    .args(["-p", &pid.to_string(), "-o", "comm="])
                    .output()
                {
                    let comm = String::from_utf8_lossy(&out.stdout);
                    if out.status.success() && comm.contains("traffic-monitor-daemon") {
                        return Some(pid);
                    }
                }
            }
        }
        if let Ok(out) = Command::new("pgrep")
            .args(["-x", "traffic-monitor-daemon"])
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if let Ok(pid) = line.trim().parse::<u32>() {
                        return Some(pid);
                    }
                }
            }
        }
        if let Ok(out) = Command::new("pgrep")
            .args(["-f", "[t]raffic-monitor-daemon run"])
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if let Ok(pid) = line.trim().parse::<u32>() {
                        return Some(pid);
                    }
                }
            }
        }
        None
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

fn read_process_metrics(pid: u32) -> (Option<f32>, Option<f32>, Option<String>) {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "%cpu=,rss=,etime="])
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                let parts: Vec<&str> = text.split_whitespace().collect();
                if parts.len() >= 3 {
                    let cpu = parts[0].parse::<f32>().ok();
                    let rss_kb = parts[1].parse::<f32>().ok();
                    let mem_mb = rss_kb.map(|kb| (kb / 1024.0 * 10.0).round() / 10.0);
                    let etime = Some(parts[2].to_string());
                    return (cpu, mem_mb, etime);
                }
            }
        }
    }
    (None, None, None)
}

fn read_recent_logs(max_lines: usize) -> Vec<String> {
    let Ok(content) = fs::read_to_string(LOG_FILE) else {
        return Vec::new();
    };
    let lines: Vec<String> = content.lines().map(|l| l.to_string()).collect();
    if lines.len() <= max_lines {
        lines
    } else {
        lines[lines.len() - max_lines..].to_vec()
    }
}

pub fn get_status(db_path: &str) -> DaemonStatus {
    let (binary_path, binary_exists) = locate_daemon_binary();
    let pid = find_running_pid();
    let running = pid.is_some();
    let (cpu_percent, mem_mb, uptime_str) = match pid {
        Some(p) => read_process_metrics(p),
        None => (None, None, None),
    };

    let target_db = if db_path.trim().is_empty() {
        default_live_db_path()
    } else {
        db_path.to_string()
    };

    let mut db_size_bytes = 0u64;
    let mut last_modified_ts = None;
    for suffix in ["", "-wal"] {
        let p_str = format!("{}{}", target_db, suffix);
        let p = Path::new(&p_str);
        if let Ok(meta) = fs::metadata(p) {
            db_size_bytes += meta.len();
            if let Ok(mtime) = meta.modified() {
                if let Ok(dur) = mtime.duration_since(UNIX_EPOCH) {
                    let ts = dur.as_secs() as i64;
                    last_modified_ts = Some(last_modified_ts.map_or(ts, |prev: i64| prev.max(ts)));
                }
            }
        }
    }

    DaemonStatus {
        running,
        pid,
        cpu_percent,
        mem_mb,
        uptime_str,
        binary_path,
        binary_exists,
        db_path: target_db,
        db_size_bytes,
        last_modified_ts,
        recent_logs: read_recent_logs(12),
        touchid_available: is_touchid_available(),
        touchid_enabled: is_touchid_enabled(),
    }
}

#[cfg(target_os = "macos")]
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(target_os = "macos")]
fn run_osascript_admin(shell_cmd: &str) -> Result<(), String> {
    let escaped = shell_cmd.replace('\\', "\\\\").replace('"', "\\\"");
    let as_script = format!(
        "do shell script \"{}\" with administrator privileges",
        escaped
    );
    let output = Command::new("osascript")
        .args(["-e", &as_script])
        .output()
        .map_err(|e| format!("拉起 macOS 管理员授权失败: {}", e))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "管理员授权被取消或执行失败".to_string()
        } else {
            format!("管理员命令执行失败: {}", err)
        });
    }
    Ok(())
}

pub fn enable_touchid(db_path: &str) -> Result<DaemonStatus, String> {
    #[cfg(target_os = "macos")]
    {
        let (bin_path, exists) = locate_daemon_binary();
        if !exists {
            return Err(format!(
                "未找到守护进程二进制文件（{}），请先在 daemon 目录执行 cargo build --release",
                bin_path
            ));
        }

        // Write root-owned helper script restricted strictly to this daemon binary's start/stop
        let tmp_script = "/tmp/traffic-monitor-ctl.tmp";
        let helper_body = format!(
            "#!/bin/sh\n\
             set -e\n\
             DAEMON_BIN={bin}\n\
             PID_FILE={pid_file}\n\
             LOG_FILE={log_file}\n\
             case \"$1\" in\n\
               start)\n\
                 shift\n\
                 DB_PATH=\"$1\"\n\
                 shift\n\
                 DB_DIR=\"$(dirname \"$DB_PATH\")\"\n\
                 mkdir -p \"$DB_DIR\" && chmod 777 \"$DB_DIR\" 2>/dev/null || true\n\
                 trap '' HUP\n\
                 \"$DAEMON_BIN\" run --db \"$DB_PATH\" \"$@\" > \"$LOG_FILE\" 2>&1 < /dev/null &\n\
                 echo $! > \"$PID_FILE\"\n\
                 ;;\n\
               stop)\n\
                 PIDS=$(pgrep -x traffic-monitor-daemon 2>/dev/null || true)\n\
                 if [ -f \"$PID_FILE\" ]; then\n\
                   PIDS=\"$PIDS $(cat \"$PID_FILE\" 2>/dev/null || true)\"\n\
                 fi\n\
                 for p in $PIDS; do kill -TERM \"$p\" 2>/dev/null || true; done\n\
                 i=0\n\
                 while [ $i -lt 15 ]; do\n\
                   ALIVE=$(pgrep -x traffic-monitor-daemon 2>/dev/null || true)\n\
                   if [ -z \"$ALIVE\" ]; then break; fi\n\
                   sleep 0.2\n\
                   i=$((i+1))\n\
                 done\n\
                 ALIVE=$(pgrep -x traffic-monitor-daemon 2>/dev/null || true)\n\
                 for p in $ALIVE; do kill -9 \"$p\" 2>/dev/null || true; done\n\
                 rm -f \"$PID_FILE\"\n\
                 ;;\n\
               *)\n\
                 echo \"Usage: $0 {{start <db_path> [args...]|stop}}\" >&2\n\
                 exit 1\n\
                 ;;\n\
             esac\n",
            bin = shell_quote(&bin_path),
            pid_file = shell_quote(PID_FILE),
            log_file = shell_quote(LOG_FILE),
        );

        fs::write(tmp_script, helper_body)
            .map_err(|e| format!("写入临时控制脚本失败: {}", e))?;

        let install_cmd = format!(
            "mkdir -p /usr/local/libexec && \
             install -o root -g wheel -m 755 {tmp} {helper} && \
             rm -f {tmp} && \
             printf '%s\\n' '%admin ALL=(root) NOPASSWD: {helper}' > {sudoers} && \
             chmod 440 {sudoers} && \
             chown root:wheel {sudoers} && \
             (visudo -cf {sudoers} || (rm -f {sudoers} && exit 1))",
            tmp = tmp_script,
            helper = HELPER_BIN,
            sudoers = SUDOERS_FILE,
        );

        run_osascript_admin(&install_cmd)?;
        Ok(get_status(db_path))
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = db_path;
        Err("当前仅在 macOS 上支持 Touch ID 指纹验证".to_string())
    }
}

pub fn disable_touchid(db_path: &str) -> Result<DaemonStatus, String> {
    #[cfg(target_os = "macos")]
    {
        let cmd = format!("rm -f {} {}", SUDOERS_FILE, HELPER_BIN);
        run_osascript_admin(&cmd)?;
        Ok(get_status(db_path))
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = db_path;
        Err("当前仅在 macOS 上支持 Touch ID 指纹验证".to_string())
    }
}

pub fn start_daemon(req: &StartDaemonRequest) -> Result<DaemonStatus, String> {
    if let Some(pid) = find_running_pid() {
        return Err(format!("后台守护进程已在运行中 (PID {})", pid));
    }

    let (bin_path, exists) = locate_daemon_binary();
    if !exists {
        return Err(format!(
            "未找到已编译的守护进程二进制文件（{}），请先在 daemon 目录执行 cargo build --release",
            bin_path
        ));
    }

    let target_db = if req.db_path.trim().is_empty() || req.db_path.ends_with("demo.db") {
        default_live_db_path()
    } else {
        req.db_path.clone()
    };

    #[cfg(target_os = "macos")]
    {
        let iface = req.iface.as_deref().unwrap_or("pktap,all");
        let mut extra_args: Vec<String> = vec![
            "--iface".to_string(),
            iface.to_string(),
            "--flush-sec".to_string(),
            "5".to_string(),
        ];
        if let Some(port) = req.proxy_port {
            if port > 0 {
                extra_args.push("--proxy-port".to_string());
                extra_args.push(port.to_string());
            }
        }
        if let Some(mb) = req.app_threshold_mb {
            if mb > 0 {
                extra_args.push("--app-threshold-mb".to_string());
                extra_args.push(mb.to_string());
            }
        }
        if let Some(mb) = req.idle_threshold_mb {
            if mb > 0 {
                extra_args.push("--idle-threshold-mb".to_string());
                extra_args.push(mb.to_string());
            }
        }
        if let Some(ref wl) = req.whitelist_apps {
            let trimmed = wl.trim();
            if !trimmed.is_empty() {
                extra_args.push("--whitelist".to_string());
                extra_args.push(trimmed.to_string());
            }
        }
        if let Some(ref api) = req.mihomo_api {
            let trimmed = api.trim();
            if !trimmed.is_empty() {
                extra_args.push("--mihomo-api".to_string());
                extra_args.push(trimmed.to_string());
            }
        }
        if let Some(ref sec) = req.mihomo_secret {
            let trimmed = sec.trim();
            if !trimmed.is_empty() {
                extra_args.push("--mihomo-secret".to_string());
                extra_args.push(trimmed.to_string());
            }
        }

        if is_touchid_enabled() {
            authenticate_touchid("验证指纹以启动 Traffic Monitor 后台流量采集")?;
            let mut cmd = Command::new("sudo");
            cmd.args(["-n", HELPER_BIN, "start", &target_db]);
            for a in &extra_args {
                cmd.arg(a);
            }
            let out = cmd
                .output()
                .map_err(|e| format!("调用免密控制脚本失败: {}", e))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(format!("通过指纹控制脚本启动失败: {}", err));
            }
        } else {
            let mut cmd_parts = vec![
                shell_quote(&bin_path),
                "run".to_string(),
                "--db".to_string(),
                shell_quote(&target_db),
            ];
            for a in &extra_args {
                cmd_parts.push(shell_quote(a));
            }

            let db_parent = Path::new(&target_db)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "/tmp".to_string());

            let shell_cmd = format!(
                "mkdir -p {} && chmod 777 {} 2>/dev/null; trap '' HUP; {} > {} 2>&1 < /dev/null & echo $! > {}",
                shell_quote(&db_parent),
                shell_quote(&db_parent),
                cmd_parts.join(" "),
                LOG_FILE,
                PID_FILE
            );
            run_osascript_admin(&shell_cmd)?;
        }

        std::thread::sleep(std::time::Duration::from_millis(800));
        let st = get_status(&target_db);
        if !st.running {
            let log_tail = st.recent_logs.join(" | ");
            return Err(if log_tail.is_empty() {
                "守护进程启动后立即退出，请点「运行日志」排查".to_string()
            } else {
                format!("守护进程启动失败: {}", log_tail)
            });
        }
        Ok(st)
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = target_db;
        Err("当前仅在 macOS 上支持桌面端一键提权启停，Windows 请通过管理员服务启动".to_string())
    }
}

pub fn stop_daemon(db_path: &str) -> Result<DaemonStatus, String> {
    let Some(pid) = find_running_pid() else {
        return Ok(get_status(db_path));
    };

    #[cfg(target_os = "macos")]
    {
        if is_touchid_enabled() {
            authenticate_touchid("验证指纹以停止 Traffic Monitor 后台流量采集")?;
            let out = Command::new("sudo")
                .args(["-n", HELPER_BIN, "stop"])
                .output()
                .map_err(|e| format!("调用免密控制脚本失败: {}", e))?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                return Err(format!("通过指纹控制脚本停止失败: {}", err));
            }
        } else {
            let shell_cmd = format!(
                "PIDS=$(pgrep -x traffic-monitor-daemon 2>/dev/null); \
                 PIDS=\"$PIDS {pid}\"; \
                 for p in $PIDS; do kill -TERM \"$p\" 2>/dev/null; done; \
                 i=0; \
                 while [ $i -lt 15 ]; do \
                   ALIVE=$(pgrep -x traffic-monitor-daemon 2>/dev/null); \
                   if [ -z \"$ALIVE\" ] && ! kill -0 {pid} 2>/dev/null; then break; fi; \
                   sleep 0.2; \
                   i=$((i+1)); \
                 done; \
                 ALIVE=$(pgrep -x traffic-monitor-daemon 2>/dev/null); \
                 for p in $ALIVE {pid}; do kill -9 \"$p\" 2>/dev/null; done; \
                 rm -f {pid_file}",
                pid = pid,
                pid_file = PID_FILE
            );
            run_osascript_admin(&shell_cmd)?;
        }

        std::thread::sleep(std::time::Duration::from_millis(300));
        let st = get_status(db_path);
        if st.running {
            return Err(format!(
                "进程 (PID {}) 仍在运行，请尝试在终端执行: sudo killall -9 traffic-monitor-daemon",
                st.pid.unwrap_or(pid)
            ));
        }
        Ok(st)
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = pid;
        Err("当前仅支持 macOS 一键停止守护进程".to_string())
    }
}
