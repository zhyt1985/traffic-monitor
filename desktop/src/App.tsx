import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import {
  ackAlert,
  ackAllAlerts,
  disableTouchId,
  enableTouchId,
  exportCsv,
  getDaemonStatus,
  getDefaultDbPath,
  getSettings,
  listAlerts,
  queryTraffic,
  saveSettings,
  seedDemoData,
  sendNativeNotification,
  startDaemon,
  stopDaemon,
  updateTrayTitle,
} from "./api";
import { AlertCenter } from "./components/AlertCenter";
import { DaemonDrawer } from "./components/DaemonDrawer";
import { SettingsModal } from "./components/SettingsModal";
import { Sparkline } from "./components/Sparkline";
import { TrafficChart } from "./components/TrafficChart";
import { TrafficTable } from "./components/TrafficTable";
import type {
  AlertItem,
  AppSettings,
  DaemonStatus,
  GroupBy,
  QueryResponse,
} from "./types";
import {
  formatBytes,
  fromDatetimeLocalValue,
  TIME_PRESETS,
  toDatetimeLocalValue,
} from "./utils";

const DEFAULT_SETTINGS: AppSettings = {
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

function formatCompactBytes(bytes: number): string {
  if (bytes < 1024) return `${Math.round(bytes)}B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(0)}K`;
  if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(0)}M`;
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(1)}G`;
}

function computeTrayRange(windowMode: string): { startTs: number; endTs: number } {
  const now = Math.floor(Date.now() / 1000);
  if (windowMode === "15m") return { startTs: now - 900, endTs: now };
  if (windowMode === "1h") return { startTs: now - 3600, endTs: now };
  const d = new Date();
  d.setHours(0, 0, 0, 0);
  return { startTs: Math.floor(d.getTime() / 1000), endTs: now };
}

function csvEscape(val: string | number | boolean): string {
  const s = String(val);
  if (s.includes(",") || s.includes('"') || s.includes("\n")) {
    return `"${s.replace(/"/g, '""')}"`;
  }
  return s;
}

export function App() {
  const [dbPath, setDbPath] = useState<string>("");
  const [presetId, setPresetId] = useState<string>("1h");
  const [startTs, setStartTs] = useState<number>(() => Math.floor(Date.now() / 1000) - 3600);
  const [endTs, setEndTs] = useState<number>(() => Math.floor(Date.now() / 1000));
  const [showCustomRange, setShowCustomRange] = useState<boolean>(false);

  const [groupBy, setGroupBy] = useState<GroupBy>("app");
  const [ifaceKind, setIfaceKind] = useState<number | null>(null);
  const [onlyFakeIp, setOnlyFakeIp] = useState<boolean>(false);
  const [onlyProxyNode, setOnlyProxyNode] = useState<boolean>(false);
  const [showAdvFilter, setShowAdvFilter] = useState<boolean>(false);
  const [appFilter, setAppFilter] = useState<string>("");
  const [domainFilter, setDomainFilter] = useState<string>("");
  const [autoRefresh, setAutoRefresh] = useState<boolean>(false);

  // Level-2 secondary overlays
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [showSettings, setShowSettings] = useState<boolean>(false);
  const [savingSettings, setSavingSettings] = useState<boolean>(false);
  const [showAlerts, setShowAlerts] = useState<boolean>(false);
  const [showDaemonDrawer, setShowDaemonDrawer] = useState<boolean>(false);

  const [data, setData] = useState<QueryResponse | null>(null);
  const [alerts, setAlerts] = useState<AlertItem[]>([]);
  const [daemonStatus, setDaemonStatus] = useState<DaemonStatus | null>(null);
  const [daemonBusy, setDaemonBusy] = useState<boolean>(false);
  const [loading, setLoading] = useState<boolean>(false);
  const [error, setError] = useState<string>("");
  const [notice, setNotice] = useState<string>("");
  const notifiedIdsRef = useRef<Set<number>>(new Set());
  const ratePrevRef = useRef<{ tsMs: number; rx: number; tx: number } | null>(null);

  useEffect(() => {
    getDefaultDbPath().then(setDbPath).catch(() => {});
    getSettings().then(setSettings).catch(() => {});

    let unlisten: (() => void) | undefined;
    listen<AppSettings>("tray-settings-changed", (ev) => {
      if (ev.payload) {
        setSettings(ev.payload);
      }
    })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const refreshDaemonStatus = useCallback(async () => {
    try {
      const st = await getDaemonStatus(dbPath);
      setDaemonStatus(st);
    } catch {
      // ignore status poll errors
    }
  }, [dbPath]);

  useEffect(() => {
    refreshDaemonStatus();
    const timer = window.setInterval(refreshDaemonStatus, 3000);
    return () => window.clearInterval(timer);
  }, [refreshDaemonStatus]);

  // Independent 5s menu bar summary updater (decoupled from main window filters)
  useEffect(() => {
    const mode = settings.show_tray_title
      ? settings.tray_display_mode || "vpn_quota"
      : "icon_only";
    if (mode === "icon_only" || !daemonStatus?.running || !dbPath) {
      updateTrayTitle("").catch(() => {});
      ratePrevRef.current = null;
      return;
    }

    let cancelled = false;
    const formatTitleFromResp = (resp: QueryResponse): string => {
      switch (mode) {
        case "total_traffic":
          return `总计 ${formatBytes(resp.app_total_bytes)}`;
        case "vpn_and_total":
          return `VPN ${formatCompactBytes(resp.app_proxy_bytes)} / ${formatCompactBytes(resp.app_total_bytes)}`;
        case "direct_traffic":
          return `直连 ${formatBytes(resp.app_direct_bytes)}`;
        case "top_app": {
          const top = resp.rows[0];
          if (!top) return "暂无流量";
          const shortName = top.app_name.replace(/\.app$/i, "").slice(0, 10);
          return `${shortName} ${formatCompactBytes(top.total_bytes)}`;
        }
        case "realtime_rate": {
          const nowMs = Date.now();
          const rx = resp.wire_summary.phys_rx_bytes;
          const tx = resp.wire_summary.phys_tx_bytes;
          const prev = ratePrevRef.current;
          ratePrevRef.current = { tsMs: nowMs, rx, tx };
          if (!prev || nowMs <= prev.tsMs) {
            return "↓0B ↑0B/s";
          }
          const dtSec = Math.max(1, (nowMs - prev.tsMs) / 1000);
          const rxRate = Math.max(0, rx - prev.rx) / dtSec;
          const txRate = Math.max(0, tx - prev.tx) / dtSec;
          return `↓${formatCompactBytes(rxRate)} ↑${formatCompactBytes(txRate)}/s`;
        }
        case "vpn_quota":
        default:
          return `VPN ${formatBytes(resp.app_proxy_bytes)}`;
      }
    };

    const tickTray = async () => {
      try {
        if (mode !== "realtime_rate" && settings.tray_window === "follow_main" && data) {
          if (!cancelled) updateTrayTitle(formatTitleFromResp(data)).catch(() => {});
          return;
        }
        const range =
          mode === "realtime_rate"
            ? computeTrayRange("15m")
            : computeTrayRange(settings.tray_window || "today");
        const resp = await queryTraffic({
          db_path: dbPath,
          start_ts: range.startTs,
          end_ts: range.endTs,
          group_by: "app",
          app_filter: null,
          domain_filter: null,
          iface_kind: null,
          only_fake_ip: false,
          only_proxy_node: false,
          limit: 5,
        });
        if (!cancelled) {
          updateTrayTitle(formatTitleFromResp(resp)).catch(() => {});
        }
      } catch {
        // ignore transient tray refresh errors
      }
    };

    tickTray();
    const timer = window.setInterval(tickTray, 5000);
    return () => {
      cancelled = true;
      window.clearInterval(timer);
    };
  }, [
    daemonStatus?.running,
    dbPath,
    settings.show_tray_title,
    settings.tray_display_mode,
    settings.tray_window,
    data,
  ]);

  const fetchAlerts = useCallback(
    async (pushNative: boolean) => {
      if (!dbPath) return;
      try {
        const list = await listAlerts(dbPath, false, 50);
        setAlerts(list);
        if (pushNative) {
          for (const a of list) {
            if (!a.acked && !notifiedIdsRef.current.has(a.id)) {
              notifiedIdsRef.current.add(a.id);
              const body = `${a.app_name}${a.domain ? ` (${a.domain})` : ""} 单分钟消耗 ${formatBytes(a.metric_val)}`;
              sendNativeNotification("Traffic Monitor 异常流量告警", body).catch(() => {});
            }
          }
        } else {
          for (const a of list) {
            notifiedIdsRef.current.add(a.id);
          }
        }
      } catch {
        // ignore if alert table is not ready yet
      }
    },
    [dbPath]
  );

  const runQuery = useCallback(async () => {
    if (!dbPath) return;
    setLoading(true);
    setError("");
    try {
      const res = await queryTraffic({
        db_path: dbPath,
        start_ts: startTs,
        end_ts: endTs,
        group_by: groupBy,
        app_filter: appFilter || null,
        domain_filter: domainFilter || null,
        iface_kind: ifaceKind,
        only_fake_ip: onlyFakeIp,
        only_proxy_node: onlyProxyNode,
        limit: 100,
      });
      setData(res);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }, [
    dbPath,
    startTs,
    endTs,
    groupBy,
    appFilter,
    domainFilter,
    ifaceKind,
    onlyFakeIp,
    onlyProxyNode,
  ]);

  useEffect(() => {
    runQuery();
  }, [runQuery]);

  useEffect(() => {
    fetchAlerts(false);
  }, [fetchAlerts]);

  useEffect(() => {
    if (!autoRefresh) return;
    const timer = window.setInterval(() => {
      const preset = TIME_PRESETS.find((p) => p.id === presetId);
      if (preset) {
        const now = Math.floor(Date.now() / 1000);
        setEndTs(now);
        setStartTs(now - preset.seconds);
      } else {
        runQuery();
      }
      fetchAlerts(true);
    }, 5000);
    return () => window.clearInterval(timer);
  }, [autoRefresh, presetId, runQuery, fetchAlerts]);

  const showTempNotice = (msg: string) => {
    setNotice(msg);
    window.setTimeout(() => {
      setNotice((prev) => (prev === msg ? "" : prev));
    }, 4500);
  };

  const applyPreset = (id: string, seconds: number) => {
    const now = Math.floor(Date.now() / 1000);
    setPresetId(id);
    setShowCustomRange(false);
    setEndTs(now);
    setStartTs(now - seconds);
  };

  const handleStartDaemon = async () => {
    setDaemonBusy(true);
    setError("");
    try {
      const st = await startDaemon({
        db_path: dbPath,
        iface: "pktap,all",
        proxy_port: settings.proxy_port,
        app_threshold_mb: settings.app_threshold_mb,
        idle_threshold_mb: settings.idle_threshold_mb,
        whitelist_apps: settings.whitelist_apps.trim() || null,
        mihomo_api: settings.mihomo_api.trim() || null,
        mihomo_secret: settings.mihomo_secret.trim() || null,
      });
      setDaemonStatus(st);
      if (st.db_path) {
        setDbPath(st.db_path);
      }
      setAutoRefresh(true);
      applyPreset("15m", 15 * 60);
      showTempNotice("后台采集已启动");
    } catch (e) {
      setError(String(e));
    } finally {
      setDaemonBusy(false);
    }
  };

  const handleStopDaemon = async () => {
    setDaemonBusy(true);
    setError("");
    try {
      const st = await stopDaemon(dbPath);
      setDaemonStatus(st);
      showTempNotice("后台采集已停止");
    } catch (e) {
      setError(String(e));
    } finally {
      setDaemonBusy(false);
    }
  };

  const handleToggleTouchId = async (enable: boolean) => {
    setDaemonBusy(true);
    setError("");
    try {
      const st = enable ? await enableTouchId(dbPath) : await disableTouchId(dbPath);
      setDaemonStatus(st);
      showTempNotice(enable ? "已启用 Touch ID 指纹验证" : "已关闭 Touch ID 指纹验证");
    } catch (e) {
      setError(String(e));
    } finally {
      setDaemonBusy(false);
    }
  };

  const handleSaveSettings = async (next: AppSettings) => {
    setSavingSettings(true);
    setError("");
    try {
      const saved = await saveSettings(next);
      setSettings(saved);
      setShowSettings(false);
      showTempNotice("偏好设置已保存（告警与代理参数将在下次启动采集时生效）");
    } catch (e) {
      setError(String(e));
    } finally {
      setSavingSettings(false);
    }
  };

  const handleExportCsv = async () => {
    if (!data || data.rows.length === 0) {
      showTempNotice("当前筛选条件下没有可导出的数据");
      return;
    }
    const headers = [
      "应用",
      "进程",
      "域名/IP",
      "是否FakeIP",
      "VPN套餐_Proxy(Bytes)",
      "直连_DIRECT(Bytes)",
      "物理直连_PHYS(Bytes)",
      "VPN隧道_TUN(Bytes)",
      "本地代理_LOOP(Bytes)",
      "下行(Bytes)",
      "上行(Bytes)",
      "总流量(Bytes)",
      "数据包数",
    ];
    const lines = [
      headers.join(","),
      ...data.rows.map((r) =>
        [
          csvEscape(r.app_name),
          csvEscape(r.proc_name),
          csvEscape(r.domain),
          r.is_fake_ip ? "1" : "0",
          r.proxy_bytes,
          r.direct_bytes,
          r.phys_bytes,
          r.vpn_bytes,
          r.loop_bytes,
          r.rx_bytes,
          r.tx_bytes,
          r.total_bytes,
          r.pkts,
        ].join(",")
      ),
    ];
    const now = new Date();
    const pad = (n: number) => String(n).padStart(2, "0");
    const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
    const filename = `traffic-monitor-${groupBy}-${stamp}.csv`;
    try {
      const savedPath = await exportCsv(filename, lines.join("\n"));
      showTempNotice(`CSV 报表已导出至: ${savedPath}`);
    } catch (e) {
      setError(String(e));
    }
  };

  const handleSeedDemo = async () => {
    try {
      setError("");
      const path = await seedDemoData(dbPath || "demo.db");
      setDbPath(path);
      applyPreset("1h", 3600);
      await fetchAlerts(false);
      setShowDaemonDrawer(false);
      showTempNotice("已加载演示数据");
    } catch (e) {
      setError(String(e));
    }
  };

  const handleDrillApp = (appName: string) => {
    setAppFilter(appName);
    setGroupBy("detail");
  };

  const handleDrillDomain = (domain: string) => {
    setDomainFilter(domain);
    setGroupBy("detail");
  };

  const handleLocateAlert = (alert: AlertItem) => {
    setPresetId("custom");
    setShowCustomRange(true);
    setStartTs(alert.triggered_at - 900);
    setEndTs(alert.triggered_at + 900);
    if (alert.app_name && alert.app_name !== "<host>") {
      setAppFilter(alert.app_name);
    }
    setDomainFilter(alert.domain ?? "");
    setGroupBy("detail");
  };

  const handleAckAlert = async (id: number) => {
    await ackAlert(dbPath, id);
    await fetchAlerts(false);
  };

  const handleAckAll = async () => {
    await ackAllAlerts(dbPath);
    await fetchAlerts(false);
  };

  const handleTestNotify = async () => {
    try {
      await sendNativeNotification(
        "Traffic Monitor 异常流量告警",
        "OneDrive.app (skydrive.wns.windows.com) 触发单分钟阈值告警：65.3 MB/分"
      );
    } catch (e) {
      setError(String(e));
    }
  };

  const running = daemonStatus?.running ?? false;
  const touchIdEnabled = daemonStatus?.touchid_enabled ?? false;
  const unackedCount = alerts.filter((a) => !a.acked).length;
  const wireTotal = data
    ? data.wire_summary.phys_rx_bytes + data.wire_summary.phys_tx_bytes
    : 0;
  const proxyQuotaPct =
    data && data.app_total_bytes > 0
      ? Math.min(100, (data.app_proxy_bytes / data.app_total_bytes) * 100)
      : 0;
  const hasAdvFilters = ifaceKind !== null || onlyFakeIp;

  return (
    <div className="layout">
      {/* Level-1 Minimalist Header */}
      <header className="topbar">
        <div className="brand">
          <div className="brand-title">
            <span className="app-logo" aria-hidden="true">
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
                <path d="M4 18V12" stroke="#60a5fa" />
                <path d="M9 18V6" stroke="#f87171" />
                <path d="M15 18V10" stroke="#34d399" />
                <path d="M20 18V8" stroke="#fbbf24" />
              </svg>
            </span>
            <h1>Traffic Monitor</h1>
            <button
              className={running ? "status-pill online" : "status-pill offline"}
              onClick={() => setShowDaemonDrawer(true)}
              title="点击查看守护进程监控、Touch ID、运行日志与数据源"
            >
              <span className={running ? "status-dot online" : "status-dot offline"} />
              <span>{running ? "采集中" : "未采集"}</span>
            </button>
          </div>

          {running ? (
            <button
              className="btn stop-btn compact"
              onClick={handleStopDaemon}
              disabled={daemonBusy}
            >
              {daemonBusy ? "停止中..." : touchIdEnabled ? "指纹停止" : "停止采集"}
            </button>
          ) : (
            <button
              className="btn start-btn compact"
              onClick={handleStartDaemon}
              disabled={daemonBusy || (daemonStatus !== null && !daemonStatus.binary_exists)}
            >
              {daemonBusy ? "启动中..." : touchIdEnabled ? "指纹启动" : "开始采集"}
            </button>
          )}
        </div>

        <div className="time-nav">
          <div className="segmented">
            {TIME_PRESETS.map((p) => (
              <button
                key={p.id}
                className={presetId === p.id && !showCustomRange ? "active" : ""}
                onClick={() => applyPreset(p.id, p.seconds)}
              >
                {p.label}
              </button>
            ))}
            <button
              className={presetId === "custom" || showCustomRange ? "active" : ""}
              onClick={() => setShowCustomRange((v) => !v)}
            >
              自定义
            </button>
          </div>
        </div>

        <div className="nav-actions">
          <button
            className="btn secondary compact"
            onClick={() => {
              runQuery();
              fetchAlerts(true);
              refreshDaemonStatus();
            }}
            disabled={loading}
            title="立即刷新数据"
          >
            {loading ? "刷新中" : "刷新"}
          </button>
          <button
            className={
              unackedCount > 0
                ? "btn alert-btn has-unread compact"
                : "btn secondary compact"
            }
            onClick={() => setShowAlerts(true)}
          >
            告警{unackedCount > 0 ? ` (${unackedCount})` : ""}
          </button>
          <button
            className="btn secondary compact"
            onClick={() => setShowDaemonDrawer(true)}
          >
            引擎与数据
          </button>
          <button
            className="btn secondary compact"
            onClick={() => setShowSettings(true)}
          >
            设置
          </button>
        </div>
      </header>

      {/* Expandable custom datetime picker (only visible when requested) */}
      {showCustomRange && (
        <div className="card custom-range-bar">
          <span className="muted">自定义时间区间：</span>
          <input
            type="datetime-local"
            value={toDatetimeLocalValue(startTs)}
            onChange={(e) => {
              const v = fromDatetimeLocalValue(e.target.value);
              if (v !== null) {
                setPresetId("custom");
                setStartTs(v);
              }
            }}
          />
          <span className="muted">至</span>
          <input
            type="datetime-local"
            value={toDatetimeLocalValue(endTs)}
            onChange={(e) => {
              const v = fromDatetimeLocalValue(e.target.value);
              if (v !== null) {
                setPresetId("custom");
                setEndTs(v);
              }
            }}
          />
          <button
            className="btn secondary compact"
            onClick={() => setShowCustomRange(false)}
          >
            收起
          </button>
        </div>
      )}

      {notice && <div className="notice-banner">{notice}</div>}

      {error && (
        <div className="error-banner">
          {error}
          <button
            className="link-inline"
            onClick={() => setShowDaemonDrawer(true)}
          >
            查看引擎与日志 →
          </button>
        </div>
      )}

      {/* Level-1 Hero KPI Strip (4 Clean Cards with Live Sparklines) */}
      <section className="kpi-grid">
        <div className="card kpi kpi-proxy">
          <div className="kpi-top">
            <span className="kpi-label">真实 VPN 套餐消耗</span>
            <span className="kpi-badge hot">{proxyQuotaPct.toFixed(1)}%</span>
          </div>
          <div className="kpi-row">
            <strong className="kpi-value proxy-hot">
              {formatBytes(data?.app_proxy_bytes ?? 0)}
            </strong>
            <Sparkline
              values={(data?.series ?? []).map((p) => p.proxy_bytes)}
              color="#ef4444"
            />
          </div>
          <div className="kpi-progress">
            <div className="kpi-progress-fill" style={{ width: `${proxyQuotaPct}%` }} />
          </div>
          <span className="kpi-sub">经 Clash/Mihomo 精准识别 Proxy 节点</span>
        </div>

        <div className="card kpi">
          <span className="kpi-label">应用真实总流量</span>
          <div className="kpi-row">
            <strong className="kpi-value">{formatBytes(data?.app_total_bytes ?? 0)}</strong>
            <Sparkline
              values={(data?.series ?? []).map((p) => p.rx_bytes + p.tx_bytes)}
              color="#3b82f6"
            />
          </div>
          <span className="kpi-sub">
            直连 DIRECT {formatBytes(data?.app_direct_bytes ?? 0)} · 粒度{" "}
            {data?.granularity ?? "1m"}
          </span>
        </div>

        <div className="card kpi">
          <span className="kpi-label">物理网卡外网总盘</span>
          <div className="kpi-row">
            <strong className="kpi-value">{formatBytes(wireTotal)}</strong>
            <Sparkline
              values={(data?.series ?? []).map((p) => p.phys_bytes + p.direct_bytes)}
              color="#10b981"
            />
          </div>
          <span className="kpi-sub">
            下行 {formatBytes(data?.wire_summary.phys_rx_bytes ?? 0)} · 上行{" "}
            {formatBytes(data?.wire_summary.phys_tx_bytes ?? 0)}
          </span>
        </div>

        <div className="card kpi">
          <span className="kpi-label">通道与去重对账</span>
          <div className="kpi-row">
            <strong className="kpi-value">
              {formatBytes(data?.wire_summary.proxy_fwd_bytes ?? 0)}
            </strong>
            <Sparkline
              values={(data?.series ?? []).map((p) => p.vpn_bytes + p.loop_bytes)}
              color="#8b5cf6"
            />
          </div>
          <span className="kpi-sub">
            TUN {formatBytes(data?.app_vpn_bytes ?? 0)} · 本地代理{" "}
            {formatBytes(data?.app_loop_bytes ?? 0)}
          </span>
        </div>
      </section>

      {/* Level-1 Trend Chart */}
      <TrafficChart
        series={data?.series ?? []}
        granularity={data?.granularity ?? "1m"}
      />

      {/* Level-1 Traffic Ranking Table */}
      <section className="card table-card">
        <div className="card-header">
          <div className="segmented">
            <button
              className={groupBy === "app" ? "active" : ""}
              onClick={() => setGroupBy("app")}
            >
              按软件
            </button>
            <button
              className={groupBy === "domain" ? "active" : ""}
              onClick={() => setGroupBy("domain")}
            >
              按域名
            </button>
            <button
              className={groupBy === "detail" ? "active" : ""}
              onClick={() => setGroupBy("detail")}
            >
              完整明细
            </button>
          </div>

          <div className="drill-bar">
            {appFilter && (
              <span className="filter-pill">
                软件: {appFilter}
                <button onClick={() => setAppFilter("")}>×</button>
              </span>
            )}
            {domainFilter && (
              <span className="filter-pill">
                域名: {domainFilter}
                <button onClick={() => setDomainFilter("")}>×</button>
              </span>
            )}

            <label className="switch-wrap">
              <span className="switch-label">仅看 VPN 套餐</span>
              <input
                className="switch-input"
                type="checkbox"
                checked={onlyProxyNode}
                onChange={(e) => setOnlyProxyNode(e.target.checked)}
              />
              <span className="switch-track" />
            </label>

            <input
              className="search-input"
              value={groupBy === "domain" ? domainFilter : appFilter}
              onChange={(e) =>
                groupBy === "domain"
                  ? setDomainFilter(e.target.value)
                  : setAppFilter(e.target.value)
              }
              placeholder={groupBy === "domain" ? "搜索域名或 IP..." : "搜索软件名..."}
            />

            <button
              className={
                showAdvFilter || hasAdvFilters
                  ? "btn secondary compact active-outline"
                  : "btn secondary compact"
              }
              onClick={() => setShowAdvFilter((v) => !v)}
            >
              筛选{hasAdvFilters ? " ●" : ""}
            </button>

            <button
              className="btn secondary compact"
              onClick={handleExportCsv}
              disabled={!data || data.rows.length === 0}
              title="导出当前筛选结果为 UTF-8 CSV 至 ~/Downloads"
            >
              导出 CSV
            </button>
          </div>
        </div>

        {/* Collapsible secondary filter strip */}
        {showAdvFilter && (
          <div className="adv-filter-bar">
            <select
              value={ifaceKind === null ? "all" : String(ifaceKind)}
              onChange={(e) =>
                setIfaceKind(e.target.value === "all" ? null : Number(e.target.value))
              }
            >
              <option value="all">全部网卡入口</option>
              <option value="0">仅物理直连 (PHYS)</option>
              <option value="1">仅 VPN / TUN</option>
              <option value="2">仅本地代理 (LOOP)</option>
            </select>

            <input
              className="search-input"
              value={domainFilter}
              onChange={(e) => setDomainFilter(e.target.value)}
              placeholder="按域名 / IP 过滤..."
            />

            <label className="toggle-inline">
              <input
                type="checkbox"
                checked={onlyFakeIp}
                onChange={(e) => setOnlyFakeIp(e.target.checked)}
              />
              仅 Fake-IP 流量
            </label>

            {(hasAdvFilters || appFilter || domainFilter) && (
              <button
                className="link-btn"
                onClick={() => {
                  setIfaceKind(null);
                  setOnlyFakeIp(false);
                  setAppFilter("");
                  setDomainFilter("");
                }}
              >
                重置筛选
              </button>
            )}
          </div>
        )}

        <TrafficTable
          groupBy={groupBy}
          rows={data?.rows ?? []}
          totalBytes={data?.app_total_bytes ?? 0}
          onDrillApp={handleDrillApp}
          onDrillDomain={handleDrillDomain}
        />
      </section>

      {/* Level-2 Overlays */}
      {showDaemonDrawer && (
        <DaemonDrawer
          status={daemonStatus}
          dbPath={dbPath}
          autoRefresh={autoRefresh}
          busy={daemonBusy}
          onApplyDbPath={(next) => {
            if (next) {
              setDbPath(next);
              showTempNotice(`已切换数据源: ${next}`);
            }
          }}
          onToggleAutoRefresh={setAutoRefresh}
          onSeedDemo={handleSeedDemo}
          onStart={handleStartDaemon}
          onStop={handleStopDaemon}
          onToggleTouchId={handleToggleTouchId}
          onClose={() => setShowDaemonDrawer(false)}
        />
      )}

      {showAlerts && (
        <AlertCenter
          alerts={alerts}
          onLocate={handleLocateAlert}
          onAck={handleAckAlert}
          onAckAll={handleAckAll}
          onTestNotify={handleTestNotify}
          onClose={() => setShowAlerts(false)}
        />
      )}

      {showSettings && (
        <SettingsModal
          settings={settings}
          saving={savingSettings}
          onSave={handleSaveSettings}
          onClose={() => setShowSettings(false)}
        />
      )}
    </div>
  );
}
