import { invoke } from "@tauri-apps/api/core";
import type {
  AlertItem,
  AppSettings,
  DaemonStatus,
  QueryRequest,
  QueryResponse,
  StartDaemonRequest,
} from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

export async function getDefaultDbPath(): Promise<string> {
  if (!isTauriRuntime()) {
    return "browser-preview-mock.db";
  }
  return invoke<string>("get_default_db_path");
}

let mockDaemonRunning = false;
let mockTouchIdEnabled = false;

export async function getDaemonStatus(dbPath: string): Promise<DaemonStatus> {
  if (!isTauriRuntime()) {
    return {
      running: mockDaemonRunning,
      pid: mockDaemonRunning ? 48210 : null,
      cpu_percent: mockDaemonRunning ? 0.8 : null,
      mem_mb: mockDaemonRunning ? 18.4 : null,
      uptime_str: mockDaemonRunning ? "02:15" : null,
      binary_path: "../daemon/target/release/traffic-monitor-daemon",
      binary_exists: true,
      db_path: dbPath || "browser-preview-mock.db",
      db_size_bytes: 245_760,
      last_modified_ts: Math.floor(Date.now() / 1000),
      recent_logs: mockDaemonRunning
        ? ["Daemon started (pid=48210, iface=pktap,all, flush=5s, mihomo=CONNECTED)."]
        : [],
      touchid_available: true,
      touchid_enabled: mockTouchIdEnabled,
    };
  }
  return invoke<DaemonStatus>("get_daemon_status", { dbPath });
}

export async function startDaemon(req: StartDaemonRequest): Promise<DaemonStatus> {
  if (!isTauriRuntime()) {
    mockDaemonRunning = true;
    return getDaemonStatus(req.db_path);
  }
  return invoke<DaemonStatus>("start_daemon", { req });
}

export async function stopDaemon(dbPath: string): Promise<DaemonStatus> {
  if (!isTauriRuntime()) {
    mockDaemonRunning = false;
    return getDaemonStatus(dbPath);
  }
  return invoke<DaemonStatus>("stop_daemon", { dbPath });
}

export async function enableTouchId(dbPath: string): Promise<DaemonStatus> {
  if (!isTauriRuntime()) {
    mockTouchIdEnabled = true;
    return getDaemonStatus(dbPath);
  }
  return invoke<DaemonStatus>("enable_touchid", { dbPath });
}

export async function disableTouchId(dbPath: string): Promise<DaemonStatus> {
  if (!isTauriRuntime()) {
    mockTouchIdEnabled = false;
    return getDaemonStatus(dbPath);
  }
  return invoke<DaemonStatus>("disable_touchid", { dbPath });
}

let mockSettings: AppSettings = {
  mihomo_api: "",
  mihomo_secret: "",
  proxy_port: null,
  app_threshold_mb: 50,
  idle_threshold_mb: 10,
  whitelist_apps: "",
  minimize_to_tray: true,
  hide_dock_on_close: true,
  show_tray_title: true,
  tray_display_mode: "vpn_quota",
  tray_window: "today",
  launch_at_login: false,
};

export async function getSettings(): Promise<AppSettings> {
  if (!isTauriRuntime()) {
    return { ...mockSettings };
  }
  return invoke<AppSettings>("get_settings");
}

export async function saveSettings(cfg: AppSettings): Promise<AppSettings> {
  if (!isTauriRuntime()) {
    mockSettings = { ...cfg };
    return { ...mockSettings };
  }
  return invoke<AppSettings>("save_settings", { cfg });
}

export async function updateTrayTitle(title: string): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke<void>("update_tray_title", { title });
}

export async function exportCsv(filename: string, content: string): Promise<string> {
  if (!isTauriRuntime()) {
    const blob = new Blob(["\uFEFF" + content], { type: "text/csv;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename.endsWith(".csv") ? filename : `${filename}.csv`;
    a.click();
    URL.revokeObjectURL(url);
    return a.download;
  }
  return invoke<string>("export_csv", { filename, content });
}

export async function seedDemoData(dbPath: string): Promise<string> {
  if (!isTauriRuntime()) {
    return "browser-preview-mock.db";
  }
  return invoke<string>("seed_demo_data", { dbPath });
}

export async function queryTraffic(req: QueryRequest): Promise<QueryResponse> {
  if (!isTauriRuntime()) {
    return buildBrowserMockResponse(req);
  }
  return invoke<QueryResponse>("query_traffic", { req });
}

let mockAlertsState: AlertItem[] = [
  {
    id: 101,
    triggered_at: Math.floor(Date.now() / 1000) - 180,
    rule_type: "threshold",
    app_name: "OneDrive.app",
    domain: "skydrive.wns.windows.com",
    metric_val: 68_500_000,
    detail_json: '{"scope":"app","threshold":52428800}',
    acked: false,
  },
  {
    id: 102,
    triggered_at: Math.floor(Date.now() / 1000) - 420,
    rule_type: "spike",
    app_name: "Google Chrome.app",
    domain: "github.com",
    metric_val: 14_200_000,
    detail_json: '{"baseline_per_min":2100000,"ratio":6.8}',
    acked: false,
  },
  {
    id: 103,
    triggered_at: Math.floor(Date.now() / 1000) - 900,
    rule_type: "idle_bg",
    app_name: "TencentDocs.app",
    domain: "docs.qq.com",
    metric_val: 12_600_000,
    detail_json: '{"idle_secs":1140,"threshold":10485760}',
    acked: false,
  },
];

export async function listAlerts(
  dbPath: string,
  onlyUnacked = false,
  limit = 50
): Promise<AlertItem[]> {
  if (!isTauriRuntime()) {
    return onlyUnacked
      ? mockAlertsState.filter((a) => !a.acked)
      : [...mockAlertsState];
  }
  return invoke<AlertItem[]>("list_alerts", { dbPath, onlyUnacked, limit });
}

export async function ackAlert(dbPath: string, alertId: number): Promise<void> {
  if (!isTauriRuntime()) {
    mockAlertsState = mockAlertsState.map((a) =>
      a.id === alertId ? { ...a, acked: true } : a
    );
    return;
  }
  await invoke<void>("ack_alert", { dbPath, alertId });
}

export async function ackAllAlerts(dbPath: string): Promise<void> {
  if (!isTauriRuntime()) {
    mockAlertsState = mockAlertsState.map((a) => ({ ...a, acked: true }));
    return;
  }
  await invoke<void>("ack_all_alerts", { dbPath });
}

export async function sendNativeNotification(
  title: string,
  body: string
): Promise<void> {
  if (!isTauriRuntime()) {
    if (typeof Notification !== "undefined" && Notification.permission === "granted") {
      new Notification(title, { body });
    }
    return;
  }
  await invoke<void>("send_native_notification", { title, body });
}

function buildBrowserMockResponse(req: QueryRequest): QueryResponse {
  const span = Math.max(60, req.end_ts - req.start_ts);
  const granularity = span <= 48 * 3600 ? "1m" : span <= 30 * 86400 ? "1h" : "1d";
  const step = granularity === "1m" ? 60 : granularity === "1h" ? 3600 : 86400;

  const rawRows = [
    {
      app_name: "OneDrive.app",
      proc_name: "OneDrive",
      domain: "skydrive.wns.windows.com",
      is_fake_ip: true,
      phys_bytes: 0,
      vpn_bytes: 2_450_000,
      loop_bytes: 34_660_000,
      proxy_bytes: 37_110_000,
      direct_bytes: 0,
      rx_bytes: 36_800_000,
      tx_bytes: 310_000,
      total_bytes: 37_110_000,
      pkts: 6291,
    },
    {
      app_name: "Google Chrome.app",
      proc_name: "Google Chrome Helper",
      domain: "github.com",
      is_fake_ip: true,
      phys_bytes: 0,
      vpn_bytes: 8_420_000,
      loop_bytes: 1_120_000,
      proxy_bytes: 9_540_000,
      direct_bytes: 0,
      rx_bytes: 8_100_000,
      tx_bytes: 1_440_000,
      total_bytes: 9_540_000,
      pkts: 2140,
    },
    {
      app_name: "TencentDocs.app",
      proc_name: "TencentDocs",
      domain: "docs.qq.com",
      is_fake_ip: true,
      phys_bytes: 420_000,
      vpn_bytes: 4_850_000,
      loop_bytes: 730_000,
      proxy_bytes: 0,
      direct_bytes: 6_000_000,
      rx_bytes: 4_600_000,
      tx_bytes: 1_400_000,
      total_bytes: 6_000_000,
      pkts: 1120,
    },
    {
      app_name: "ChatGPT.app",
      proc_name: "codex",
      domain: "chatgpt.com",
      is_fake_ip: false,
      phys_bytes: 0,
      vpn_bytes: 590_000,
      loop_bytes: 2_150_000,
      proxy_bytes: 2_740_000,
      direct_bytes: 0,
      rx_bytes: 2_310_000,
      tx_bytes: 430_000,
      total_bytes: 2_740_000,
      pkts: 640,
    },
    {
      app_name: "Gemini.app",
      proc_name: "agy",
      domain: "daily-cloudcode-pa.googleapis.com",
      is_fake_ip: true,
      phys_bytes: 0,
      vpn_bytes: 1_850_000,
      loop_bytes: 840_000,
      proxy_bytes: 2_690_000,
      direct_bytes: 0,
      rx_bytes: 2_010_000,
      tx_bytes: 680_000,
      total_bytes: 2_690_000,
      pkts: 590,
    },
    {
      app_name: "WeChat.app",
      proc_name: "WeChat",
      domain: "2408:80f1:21:5000::13",
      is_fake_ip: false,
      phys_bytes: 1_320_000,
      vpn_bytes: 0,
      loop_bytes: 0,
      proxy_bytes: 0,
      direct_bytes: 1_320_000,
      rx_bytes: 820_000,
      tx_bytes: 500_000,
      total_bytes: 1_320_000,
      pkts: 310,
    },
  ];

  const filtered = rawRows.filter((r) => {
    if (req.app_filter && !r.app_name.toLowerCase().includes(req.app_filter.toLowerCase())) {
      return false;
    }
    if (req.domain_filter && !r.domain.toLowerCase().includes(req.domain_filter.toLowerCase())) {
      return false;
    }
    if (req.only_fake_ip && !r.is_fake_ip) return false;
    if (req.only_proxy_node && r.proxy_bytes === 0) return false;
    if (req.iface_kind === 0 && r.phys_bytes === 0) return false;
    if (req.iface_kind === 1 && r.vpn_bytes === 0) return false;
    if (req.iface_kind === 2 && r.loop_bytes === 0) return false;
    return true;
  });

  const app_total_bytes = filtered.reduce((s, r) => s + r.total_bytes, 0);
  const app_phys_bytes = filtered.reduce((s, r) => s + r.phys_bytes, 0);
  const app_vpn_bytes = filtered.reduce((s, r) => s + r.vpn_bytes, 0);
  const app_loop_bytes = filtered.reduce((s, r) => s + r.loop_bytes, 0);
  const app_proxy_bytes = filtered.reduce((s, r) => s + r.proxy_bytes, 0);
  const app_direct_bytes = filtered.reduce((s, r) => s + r.direct_bytes, 0);

  const count = 24;
  const series = Array.from({ length: count }, (_, i) => {
    const ts = req.end_ts - (count - 1 - i) * step;
    const factor = 0.5 + ((i * 7) % 10) / 10;
    return {
      ts,
      rx_bytes: Math.round((app_total_bytes / count) * 0.85 * factor),
      tx_bytes: Math.round((app_total_bytes / count) * 0.15 * factor),
      phys_bytes: Math.round((app_phys_bytes / count) * factor),
      vpn_bytes: Math.round((app_vpn_bytes / count) * factor),
      loop_bytes: Math.round((app_loop_bytes / count) * factor),
      proxy_bytes: Math.round((app_proxy_bytes / count) * factor),
      direct_bytes: Math.round((app_direct_bytes / count) * factor),
    };
  });

  return {
    granularity,
    start_ts: req.start_ts,
    end_ts: req.end_ts,
    app_total_bytes,
    app_phys_bytes,
    app_vpn_bytes,
    app_loop_bytes,
    app_proxy_bytes,
    app_direct_bytes,
    wire_summary: {
      phys_rx_bytes: Math.round(app_total_bytes * 0.92),
      phys_tx_bytes: Math.round(app_total_bytes * 0.13),
      proxy_fwd_bytes: Math.round((app_vpn_bytes + app_loop_bytes) * 2),
    },
    rows: filtered,
    series,
  };
}
