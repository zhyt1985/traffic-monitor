export type GroupBy = "app" | "domain" | "detail";

export interface QueryRequest {
  db_path: string;
  start_ts: number;
  end_ts: number;
  group_by: GroupBy;
  app_filter?: string | null;
  domain_filter?: string | null;
  iface_kind?: number | null;
  only_fake_ip: boolean;
  only_proxy_node: boolean;
  limit?: number;
}

export interface TrafficStatRow {
  app_name: string;
  proc_name: string;
  domain: string;
  is_fake_ip: boolean;
  phys_bytes: number;
  vpn_bytes: number;
  loop_bytes: number;
  proxy_bytes: number;
  direct_bytes: number;
  rx_bytes: number;
  tx_bytes: number;
  total_bytes: number;
  pkts: number;
}

export interface TimeSeriesPoint {
  ts: number;
  rx_bytes: number;
  tx_bytes: number;
  phys_bytes: number;
  vpn_bytes: number;
  loop_bytes: number;
  proxy_bytes: number;
  direct_bytes: number;
}

export interface WireSummary {
  phys_rx_bytes: number;
  phys_tx_bytes: number;
  proxy_fwd_bytes: number;
}

export interface QueryResponse {
  granularity: string;
  start_ts: number;
  end_ts: number;
  app_total_bytes: number;
  app_phys_bytes: number;
  app_vpn_bytes: number;
  app_loop_bytes: number;
  app_proxy_bytes: number;
  app_direct_bytes: number;
  wire_summary: WireSummary;
  rows: TrafficStatRow[];
  series: TimeSeriesPoint[];
}

export interface AlertItem {
  id: number;
  triggered_at: number;
  rule_type: "threshold" | "spike" | "idle_bg" | "new_proc" | string;
  app_name: string;
  domain?: string | null;
  metric_val: number;
  detail_json: string;
  acked: boolean;
}

export interface StartDaemonRequest {
  db_path: string;
  iface?: string | null;
  proxy_port?: number | null;
  app_threshold_mb?: number | null;
  idle_threshold_mb?: number | null;
  whitelist_apps?: string | null;
  mihomo_api?: string | null;
  mihomo_secret?: string | null;
}

export type TrayDisplayMode =
  | "vpn_quota"
  | "total_traffic"
  | "vpn_and_total"
  | "realtime_rate"
  | "top_app"
  | "direct_traffic"
  | "icon_only";

export type TrayWindowMode = "today" | "1h" | "15m" | "follow_main";

export interface AppSettings {
  mihomo_api: string;
  mihomo_secret: string;
  proxy_port: number | null;
  app_threshold_mb: number;
  idle_threshold_mb: number;
  whitelist_apps: string;
  minimize_to_tray: boolean;
  hide_dock_on_close: boolean;
  show_tray_title: boolean;
  tray_display_mode: TrayDisplayMode;
  tray_window: TrayWindowMode;
  launch_at_login: boolean;
}

export interface DaemonStatus {
  running: boolean;
  pid: number | null;
  cpu_percent: number | null;
  mem_mb: number | null;
  uptime_str: string | null;
  binary_path: string;
  binary_exists: boolean;
  db_path: string;
  db_size_bytes: number;
  last_modified_ts: number | null;
  recent_logs: string[];
  touchid_available: boolean;
  touchid_enabled: boolean;
}
