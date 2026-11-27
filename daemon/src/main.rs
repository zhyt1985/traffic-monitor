mod capture;
mod engine;
mod model;
mod storage;

use crate::capture::{create_platform_capture, CaptureConfig};
use crate::engine::aggregator::{AggregatorConfig, TrafficAggregator};
use crate::engine::anomaly::{query_system_idle_secs, AnomalyConfig, AnomalyDetector};
use crate::engine::route_api::{MihomoClient, MihomoConfig};
use crate::model::{GroupBy, IfaceKind, TimeRangeQuery};
use crate::storage::sqlite::SqliteStore;
use std::env;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static RUNNING: AtomicBool = AtomicBool::new(true);

#[cfg(unix)]
extern "C" fn handle_termination_signal(_sig: libc::c_int) {
    RUNNING.store(false, Ordering::SeqCst);
}

#[cfg(unix)]
fn install_signal_handlers() {
    unsafe {
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
        // Use sigaction without SA_RESTART so SIGTERM/SIGINT immediately interrupts blocking libpcap reads.
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = handle_termination_signal as usize;
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_flags = 0;
        libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
        libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
    }
}

#[cfg(not(unix))]
fn install_signal_handlers() {}

#[cfg(unix)]
fn relax_sqlite_permissions(db_path: &str) {
    use std::os::unix::fs::PermissionsExt;
    for suffix in ["", "-wal", "-shm"] {
        let p = format!("{}{}", db_path, suffix);
        if let Ok(meta) = std::fs::metadata(&p) {
            let mut perms = meta.permissions();
            perms.set_mode(0o666);
            let _ = std::fs::set_permissions(&p, perms);
        }
    }
}

#[cfg(not(unix))]
fn relax_sqlite_permissions(_db_path: &str) {}

fn now_unix_sec() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn print_usage() {
    println!("Traffic Monitor Daemon (macOS & Windows)");
    println!();
    println!("Usage:");
    println!("  traffic-monitor-daemon run [--db <path>] [--iface <iface>] [--flush-sec <5>] [--raw-proxy] [--proxy-port <port>] [--mihomo-api <url>] [--mihomo-secret <token>] [--app-threshold-mb <50>] [--idle-threshold-mb <10>] [--whitelist <app1,app2>]");
    println!("  traffic-monitor-daemon query --db <path> --from <unix_ts> --to <unix_ts> [--group app|domain|detail] [--app <sub..>] [--domain <sub..>] [--iface-kind phys|vpn|loop] [--only-fake-ip] [--only-proxy] [--limit 50]");
    println!("  traffic-monitor-daemon alerts --db <path> [--unacked] [--limit 50]");
    println!("  traffic-monitor-daemon rollup --db <path>");
}

fn cmd_run(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut db_path = "traffic-monitor.db".to_string();
    let mut cap_cfg = CaptureConfig::default();
    let mut agg_cfg = AggregatorConfig::default();
    let mut anom_cfg = AnomalyConfig::default();
    let mut mihomo_cfg = MihomoConfig::default();
    let mut flush_sec = 5u64;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" if i + 1 < args.len() => {
                db_path = args[i + 1].clone();
                i += 2;
            }
            "--iface" if i + 1 < args.len() => {
                cap_cfg.interface = args[i + 1].clone();
                i += 2;
            }
            "--flush-sec" if i + 1 < args.len() => {
                flush_sec = args[i + 1].parse().unwrap_or(5).max(1);
                i += 2;
            }
            "--raw-proxy" => {
                agg_cfg.dedup_proxy = false;
                i += 1;
            }
            "--proxy-proc" if i + 1 < args.len() => {
                agg_cfg.custom_proxy_procs.push(args[i + 1].clone());
                i += 2;
            }
            "--proxy-port" if i + 1 < args.len() => {
                if let Ok(p) = args[i + 1].parse::<u16>() {
                    agg_cfg.local_proxy_ports.insert(p);
                }
                i += 2;
            }
            "--mihomo-api" if i + 1 < args.len() => {
                let v = args[i + 1].trim().to_string();
                if !v.is_empty() {
                    mihomo_cfg.api_url = Some(v);
                }
                i += 2;
            }
            "--mihomo-secret" if i + 1 < args.len() => {
                let v = args[i + 1].trim().to_string();
                if !v.is_empty() {
                    mihomo_cfg.secret = Some(v);
                }
                i += 2;
            }
            "--app-threshold-mb" if i + 1 < args.len() => {
                if let Ok(mb) = args[i + 1].parse::<u64>() {
                    anom_cfg.app_minute_threshold_bytes = mb * 1024 * 1024;
                }
                i += 2;
            }
            "--idle-threshold-mb" if i + 1 < args.len() => {
                if let Ok(mb) = args[i + 1].parse::<u64>() {
                    anom_cfg.idle_bg_threshold_bytes = mb * 1024 * 1024;
                }
                i += 2;
            }
            "--whitelist" if i + 1 < args.len() => {
                for item in args[i + 1].split(',') {
                    let s = item.trim();
                    if !s.is_empty() {
                        anom_cfg.whitelist_apps.insert(s.to_string());
                    }
                }
                i += 2;
            }
            _ => i += 1,
        }
    }

    RUNNING.store(true, Ordering::SeqCst);
    install_signal_handlers();

    let mut store = SqliteStore::open(&db_path)?;
    relax_sqlite_permissions(&db_path);

    let mut cap = create_platform_capture()?;
    cap.start(&cap_cfg)?;

    let mut agg = TrafficAggregator::new(agg_cfg);
    let mut detector = AnomalyDetector::new(anom_cfg);
    if let Ok(baselines) = store.load_app_baselines(now_unix_sec()) {
        detector.update_baselines(baselines);
    }

    let mut mihomo_client = MihomoClient::new(mihomo_cfg);
    let init_snap = mihomo_client.poll_snapshot();
    let mut mihomo_was_connected = init_snap.connected;
    let mihomo_status = if init_snap.connected {
        format!("CONNECTED ({})", init_snap.endpoint)
    } else {
        "NOT_DETECTED (will retry)".to_string()
    };
    agg.update_mihomo_snapshot(init_snap);

    println!(
        "Daemon started (pid={}, iface={}, db={}, flush={}s, mihomo={}).",
        std::process::id(),
        cap_cfg.interface,
        db_path,
        flush_sec,
        mihomo_status
    );
    let _ = std::io::Write::flush(&mut std::io::stdout());

    let mut last_flush = Instant::now();
    let mut last_mihomo = Instant::now();
    let mut last_rollup = Instant::now();

    while RUNNING.load(Ordering::Relaxed) {
        if let Some(ev) = cap.next_event()? {
            agg.ingest(&ev);
        }

        if last_mihomo.elapsed() >= Duration::from_secs(2) {
            let snap = mihomo_client.poll_snapshot();
            if snap.connected != mihomo_was_connected {
                mihomo_was_connected = snap.connected;
                if snap.connected {
                    println!("[MIHOMO] Connected to External Controller: {}", snap.endpoint);
                } else {
                    println!("[MIHOMO] External Controller disconnected; retrying in background");
                }
                let _ = std::io::Write::flush(&mut std::io::stdout());
            }
            agg.update_mihomo_snapshot(snap);
            last_mihomo = Instant::now();
        }

        if last_flush.elapsed() >= Duration::from_secs(flush_sec) {
            let (app_b, wire_b) = agg.drain_buckets();
            store.flush_buckets(&app_b, &wire_b)?;
            relax_sqlite_permissions(&db_path);

            let now = now_unix_sec();
            let idle_secs = query_system_idle_secs();
            let alerts = detector.evaluate(&app_b, now, idle_secs);
            if !alerts.is_empty() {
                for a in &alerts {
                    println!(
                        "[ALERT] rule={} app={} domain={} bytes={} detail={}",
                        a.rule_type,
                        a.app_name,
                        a.domain.as_deref().unwrap_or("-"),
                        a.metric_val,
                        a.detail_json
                    );
                }
                let _ = std::io::Write::flush(&mut std::io::stdout());
                store.insert_alert_events(&alerts)?;
            }
            last_flush = Instant::now();
        }

        if last_rollup.elapsed() >= Duration::from_secs(300) {
            let now = now_unix_sec();
            store.run_rollup_and_retention(now)?;
            if let Ok(baselines) = store.load_app_baselines(now) {
                detector.update_baselines(baselines);
            }
            last_rollup = Instant::now();
        }
    }

    println!("Daemon shutting down gracefully, flushing remaining buckets...");
    let (app_b, wire_b) = agg.drain_buckets();
    store.flush_buckets(&app_b, &wire_b)?;
    relax_sqlite_permissions(&db_path);
    cap.stop();
    println!("Daemon stopped cleanly.");
    Ok(())
}

fn cmd_query(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut db_path = "traffic-monitor.db".to_string();
    let now = now_unix_sec();
    let mut req = TimeRangeQuery {
        start_ts: now - 3600,
        end_ts: now,
        group_by: GroupBy::App,
        app_filter: None,
        domain_filter: None,
        iface_kind: None,
        only_fake_ip: false,
        only_proxy_node: false,
        limit: 50,
    };

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" if i + 1 < args.len() => {
                db_path = args[i + 1].clone();
                i += 2;
            }
            "--from" if i + 1 < args.len() => {
                req.start_ts = args[i + 1].parse()?;
                i += 2;
            }
            "--to" if i + 1 < args.len() => {
                req.end_ts = args[i + 1].parse()?;
                i += 2;
            }
            "--group" if i + 1 < args.len() => {
                req.group_by = match args[i + 1].as_str() {
                    "domain" => GroupBy::Domain,
                    "detail" => GroupBy::Detail,
                    _ => GroupBy::App,
                };
                i += 2;
            }
            "--app" if i + 1 < args.len() => {
                req.app_filter = Some(args[i + 1].clone());
                i += 2;
            }
            "--domain" if i + 1 < args.len() => {
                req.domain_filter = Some(args[i + 1].clone());
                i += 2;
            }
            "--iface-kind" if i + 1 < args.len() => {
                req.iface_kind = match args[i + 1].as_str() {
                    "phys" => Some(IfaceKind::Phys),
                    "vpn" => Some(IfaceKind::Vpn),
                    "loop" => Some(IfaceKind::Loop),
                    _ => None,
                };
                i += 2;
            }
            "--only-fake-ip" => {
                req.only_fake_ip = true;
                i += 1;
            }
            "--only-proxy" => {
                req.only_proxy_node = true;
                i += 1;
            }
            "--limit" if i + 1 < args.len() => {
                req.limit = args[i + 1].parse().unwrap_or(50);
                i += 2;
            }
            _ => i += 1,
        }
    }

    let store = SqliteStore::open(&db_path)?;
    let resp = store.query_traffic(&req)?;
    println!("{}", serde_json::to_string_pretty(&resp)?);
    Ok(())
}

fn cmd_alerts(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut db_path = "traffic-monitor.db".to_string();
    let mut only_unacked = false;
    let mut limit = 50usize;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--db" if i + 1 < args.len() => {
                db_path = args[i + 1].clone();
                i += 2;
            }
            "--unacked" => {
                only_unacked = true;
                i += 1;
            }
            "--limit" if i + 1 < args.len() => {
                limit = args[i + 1].parse().unwrap_or(50);
                i += 2;
            }
            _ => i += 1,
        }
    }

    let store = SqliteStore::open(&db_path)?;
    let alerts = store.list_alerts(only_unacked, limit)?;
    println!("{}", serde_json::to_string_pretty(&alerts)?);
    Ok(())
}

fn cmd_rollup(args: &[String]) -> Result<(), Box<dyn std::error::Error>> {
    let mut db_path = "traffic-monitor.db".to_string();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--db" && i + 1 < args.len() {
            db_path = args[i + 1].clone();
            i += 2;
        } else {
            i += 1;
        }
    }
    let mut store = SqliteStore::open(&db_path)?;
    store.run_rollup_and_retention(now_unix_sec())?;
    println!("Rollup (1m -> 1h -> 1d) and retention cleanup completed for {}", db_path);
    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        print_usage();
        return;
    }

    let res = match args[1].as_str() {
        "run" => cmd_run(&args[2..]),
        "query" => cmd_query(&args[2..]),
        "alerts" => cmd_alerts(&args[2..]),
        "rollup" => cmd_rollup(&args[2..]),
        "-h" | "--help" => {
            print_usage();
            Ok(())
        }
        other => {
            eprintln!("Unknown subcommand: {}", other);
            print_usage();
            std::process::exit(1);
        }
    };

    if let Err(e) = res {
        eprintln!("Error: {}", e);
        std::process::exit(1);
    }
}
