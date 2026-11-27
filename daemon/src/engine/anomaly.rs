use crate::model::{AlertEvent, MinuteBucket};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
pub struct AnomalyConfig {
    /// Single-app per-minute byte threshold (default: 50 MiB/min)
    pub app_minute_threshold_bytes: u64,
    /// Host-wide per-minute byte threshold (default: 100 MiB/min)
    pub host_minute_threshold_bytes: u64,
    /// Multiplier over 7-day per-minute baseline to trigger a spike alert (default: 5.0x)
    pub spike_multiplier: f64,
    /// Minimum per-minute bytes required before evaluating a baseline spike (default: 5 MiB/min)
    pub spike_min_bytes: u64,
    /// System idle duration in seconds to consider the machine idle/locked (default: 600s = 10m)
    pub idle_threshold_secs: u64,
    /// Per-minute bytes threshold for background traffic while idle (default: 10 MiB/min)
    pub idle_bg_threshold_bytes: u64,
    /// Cooldown in seconds per (rule_type, app_name) to avoid alert storms (default: 300s)
    pub cooldown_secs: i64,
    /// Case-insensitive app substrings excluded from anomaly alerts
    pub whitelist_apps: HashSet<String>,
}

impl Default for AnomalyConfig {
    fn default() -> Self {
        Self {
            app_minute_threshold_bytes: 50 * 1024 * 1024,
            host_minute_threshold_bytes: 100 * 1024 * 1024,
            spike_multiplier: 5.0,
            spike_min_bytes: 5 * 1024 * 1024,
            idle_threshold_secs: 600,
            idle_bg_threshold_bytes: 10 * 1024 * 1024,
            cooldown_secs: 300,
            whitelist_apps: HashSet::new(),
        }
    }
}

pub struct AnomalyDetector {
    cfg: AnomalyConfig,
    /// Historical per-minute average bytes per app (loaded from 7-day SQLite history)
    app_baselines: HashMap<String, f64>,
    /// Cooldown tracker: (rule_type, app_name) -> last_triggered_ts
    last_alert_ts: HashMap<(String, String), i64>,
}

impl AnomalyDetector {
    pub fn new(cfg: AnomalyConfig) -> Self {
        Self {
            cfg,
            app_baselines: HashMap::new(),
            last_alert_ts: HashMap::new(),
        }
    }

    pub fn update_baselines(&mut self, baselines: HashMap<String, f64>) {
        self.app_baselines = baselines;
    }

    fn is_whitelisted(&self, app_name: &str) -> bool {
        let lower = app_name.to_ascii_lowercase();
        self.cfg
            .whitelist_apps
            .iter()
            .any(|w| !w.is_empty() && lower.contains(&w.to_ascii_lowercase()))
    }

    fn allow_and_mark(&mut self, rule_type: &str, app_name: &str, now_ts: i64) -> bool {
        let key = (rule_type.to_string(), app_name.to_string());
        if let Some(&prev) = self.last_alert_ts.get(&key) {
            if now_ts - prev < self.cfg.cooldown_secs {
                return false;
            }
        }
        self.last_alert_ts.insert(key, now_ts);
        true
    }

    /// Evaluate a freshly drained batch of 1-minute buckets and return any newly triggered alerts.
    pub fn evaluate(
        &mut self,
        buckets: &[MinuteBucket],
        now_ts: i64,
        system_idle_secs: u64,
    ) -> Vec<AlertEvent> {
        if buckets.is_empty() {
            return Vec::new();
        }

        // Group current batch by app_name -> (total_bytes, top_domain, top_domain_bytes)
        let mut by_app: HashMap<String, (u64, String, u64)> = HashMap::new();
        let mut host_total: u64 = 0;

        for b in buckets {
            let bytes = b.rx_bytes + b.tx_bytes;
            host_total += bytes;
            let entry = by_app
                .entry(b.app_name.clone())
                .or_insert_with(|| (0, String::new(), 0));
            entry.0 += bytes;
            if bytes >= entry.2 {
                entry.1 = b.domain.clone();
                entry.2 = bytes;
            }
        }

        let mut alerts = Vec::new();
        let is_idle = system_idle_secs >= self.cfg.idle_threshold_secs;

        // 1. Host-wide per-minute threshold check
        if host_total >= self.cfg.host_minute_threshold_bytes
            && self.allow_and_mark("threshold", "<host>", now_ts)
        {
            let top_app = by_app
                .iter()
                .max_by_key(|(_, (tot, _, _))| *tot)
                .map(|(a, _)| a.clone())
                .unwrap_or_else(|| "<host>".to_string());
            alerts.push(AlertEvent {
                id: 0,
                triggered_at: now_ts,
                rule_type: "threshold".to_string(),
                app_name: top_app.clone(),
                domain: None,
                metric_val: host_total,
                detail_json: format!(
                    "{{\"scope\":\"host\",\"threshold\":{},\"top_app\":\"{}\"}}",
                    self.cfg.host_minute_threshold_bytes, top_app
                ),
                acked: false,
            });
        }

        // 2. Per-app checks: static threshold, baseline spike, and idle background consumption
        for (app_name, (total_bytes, top_domain, _)) in &by_app {
            if self.is_whitelisted(app_name) {
                continue;
            }
            let dom_opt = if top_domain.is_empty() {
                None
            } else {
                Some(top_domain.clone())
            };

            // 2a. Static per-app threshold
            if *total_bytes >= self.cfg.app_minute_threshold_bytes
                && self.allow_and_mark("threshold", app_name, now_ts)
            {
                alerts.push(AlertEvent {
                    id: 0,
                    triggered_at: now_ts,
                    rule_type: "threshold".to_string(),
                    app_name: app_name.clone(),
                    domain: dom_opt.clone(),
                    metric_val: *total_bytes,
                    detail_json: format!(
                        "{{\"scope\":\"app\",\"threshold\":{}}}",
                        self.cfg.app_minute_threshold_bytes
                    ),
                    acked: false,
                });
            }

            // 2b. Dynamic baseline spike (7-day per-minute average)
            if *total_bytes >= self.cfg.spike_min_bytes {
                if let Some(&baseline) = self.app_baselines.get(app_name) {
                    if baseline > 0.0 && (*total_bytes as f64) >= baseline * self.cfg.spike_multiplier
                        && self.allow_and_mark("spike", app_name, now_ts)
                    {
                        let ratio = (*total_bytes as f64) / baseline;
                        alerts.push(AlertEvent {
                            id: 0,
                            triggered_at: now_ts,
                            rule_type: "spike".to_string(),
                            app_name: app_name.clone(),
                            domain: dom_opt.clone(),
                            metric_val: *total_bytes,
                            detail_json: format!(
                                "{{\"baseline_per_min\":{:.0},\"ratio\":{:.1}}}",
                                baseline, ratio
                            ),
                            acked: false,
                        });
                    }
                }
            }

            // 2c. Idle / screen-locked background consumption
            if is_idle
                && *total_bytes >= self.cfg.idle_bg_threshold_bytes
                && self.allow_and_mark("idle_bg", app_name, now_ts)
            {
                alerts.push(AlertEvent {
                    id: 0,
                    triggered_at: now_ts,
                    rule_type: "idle_bg".to_string(),
                    app_name: app_name.clone(),
                    domain: dom_opt,
                    metric_val: *total_bytes,
                    detail_json: format!(
                        "{{\"idle_secs\":{},\"threshold\":{}}}",
                        system_idle_secs, self.cfg.idle_bg_threshold_bytes
                    ),
                    acked: false,
                });
            }
        }

        alerts
    }
}

/// Query OS HID idle time in seconds (for idle/screen-locked background traffic detection).
pub fn query_system_idle_secs() -> u64 {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("ioreg")
            .args(["-c", "IOHIDSystem", "-d", "4"])
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if let Some(pos) = line.find("\"HIDIdleTime\" = ") {
                    let rest = line[pos + 16..].trim();
                    if let Ok(ns) = rest.parse::<u64>() {
                        return ns / 1_000_000_000;
                    }
                }
            }
        }
        0
    }
    #[cfg(not(target_os = "macos"))]
    {
        // TODO(Windows): Wire Win32 GetLastInputInfo() for idle duration detection.
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::IfaceKind;

    fn make_bucket(app: &str, domain: &str, rx: u64, tx: u64) -> MinuteBucket {
        MinuteBucket {
            ts_min: 1_760_000_040,
            app_name: app.to_string(),
            exec_path: String::new(),
            proc_name: app.to_string(),
            domain: domain.to_string(),
            iface_kind: IfaceKind::Vpn,
            is_fake_ip: true,
            rx_bytes: rx,
            tx_bytes: tx,
            pkts: 100,
            proxy_bytes: rx + tx,
            direct_bytes: 0,
        }
    }

    #[test]
    fn test_threshold_spike_idle_whitelist_and_cooldown() {
        let mut cfg = AnomalyConfig::default();
        cfg.app_minute_threshold_bytes = 20_000_000;
        cfg.host_minute_threshold_bytes = 100_000_000;
        cfg.spike_min_bytes = 5_000_000;
        cfg.spike_multiplier = 5.0;
        cfg.idle_threshold_secs = 600;
        cfg.idle_bg_threshold_bytes = 8_000_000;
        cfg.cooldown_secs = 300;
        cfg.whitelist_apps.insert("SafeBackup.app".to_string());

        let mut det = AnomalyDetector::new(cfg);
        let mut baselines = HashMap::new();
        baselines.insert("SuspiciousApp.app".to_string(), 1_000_000.0);
        det.update_baselines(baselines);

        let batch = vec![
            make_bucket("SuspiciousApp.app", "cdn.example.com", 25_000_000, 500_000),
            make_bucket("SafeBackup.app", "backup.example.com", 40_000_000, 0),
        ];

        // Idle for 900s -> SuspiciousApp triggers threshold + spike + idle_bg; SafeBackup is whitelisted
        let alerts = det.evaluate(&batch, 1_760_000_100, 900);
        let rules: HashSet<String> = alerts
            .iter()
            .filter(|a| a.app_name == "SuspiciousApp.app")
            .map(|a| a.rule_type.clone())
            .collect();
        assert!(rules.contains("threshold"));
        assert!(rules.contains("spike"));
        assert!(rules.contains("idle_bg"));
        assert!(!alerts.iter().any(|a| a.app_name == "SafeBackup.app"));

        // Immediate re-evaluation within cooldown should emit zero alerts
        let dup = det.evaluate(&batch, 1_760_000_160, 960);
        assert!(dup.is_empty());
    }
}
