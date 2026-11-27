import { useEffect, useState } from "react";
import type { AppSettings, TrayDisplayMode, TrayWindowMode } from "../types";

interface Props {
  settings: AppSettings;
  saving: boolean;
  onSave: (next: AppSettings) => void;
  onClose: () => void;
}

type TabId = "alerts" | "proxy" | "desktop";

const TRAY_MODE_OPTIONS: Array<{
  value: TrayDisplayMode;
  label: string;
  preview: string;
}> = [
  { value: "vpn_quota", label: "VPN 套餐消耗（默认）", preview: "VPN 367.2 MB" },
  { value: "total_traffic", label: "应用总流量", preview: "总计 635.5 MB" },
  { value: "vpn_and_total", label: "VPN 套餐 + 总流量", preview: "VPN 367M / 635M" },
  { value: "realtime_rate", label: "实时网速 (下行/上行)", preview: "↓1.8M ↑120K/s" },
  { value: "top_app", label: "Top 消耗应用", preview: "OneDrive 367M" },
  { value: "direct_traffic", label: "直连流量 (DIRECT)", preview: "直连 268.2 MB" },
  { value: "icon_only", label: "仅显示图标（极简模式）", preview: "" },
];

const TRAY_WINDOW_OPTIONS: Array<{ value: TrayWindowMode; label: string }> = [
  { value: "today", label: "今日累计（推荐）" },
  { value: "1h", label: "最近 1 小时" },
  { value: "15m", label: "最近 15 分钟" },
  { value: "follow_main", label: "跟随主窗口时间范围" },
];

export function SettingsModal({ settings, saving, onSave, onClose }: Props) {
  const [tab, setTab] = useState<TabId>("alerts");
  const [draft, setDraft] = useState<AppSettings>(settings);
  const [proxyPortStr, setProxyPortStr] = useState<string>(
    settings.proxy_port ? String(settings.proxy_port) : ""
  );

  useEffect(() => {
    setDraft(settings);
    setProxyPortStr(settings.proxy_port ? String(settings.proxy_port) : "");
  }, [settings]);

  const effectiveMode: TrayDisplayMode = draft.show_tray_title
    ? draft.tray_display_mode || "vpn_quota"
    : "icon_only";
  const currentPreview =
    TRAY_MODE_OPTIONS.find((o) => o.value === effectiveMode)?.preview ?? "";
  const windowDisabled =
    effectiveMode === "icon_only" || effectiveMode === "realtime_rate";

  const handleModeChange = (mode: TrayDisplayMode) => {
    setDraft({
      ...draft,
      tray_display_mode: mode,
      show_tray_title: mode !== "icon_only",
    });
  };

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const portNum = Number(proxyPortStr.trim());
    onSave({
      ...draft,
      proxy_port:
        Number.isInteger(portNum) && portNum > 0 && portNum <= 65535 ? portNum : null,
      app_threshold_mb: Math.max(1, Math.floor(Number(draft.app_threshold_mb) || 50)),
      idle_threshold_mb: Math.max(1, Math.floor(Number(draft.idle_threshold_mb) || 10)),
    });
  };

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card card" onClick={(e) => e.stopPropagation()}>
        <div className="modal-header">
          <div>
            <h2>偏好设置</h2>
            <span className="muted">自动保存至 ~/.traffic-monitor/settings.json</span>
          </div>
          <button className="btn secondary" onClick={onClose}>
            关闭
          </button>
        </div>

        <div className="modal-tabs">
          <button
            type="button"
            className={tab === "alerts" ? "tab-btn active" : "tab-btn"}
            onClick={() => setTab("alerts")}
          >
            告警策略
          </button>
          <button
            type="button"
            className={tab === "proxy" ? "tab-btn active" : "tab-btn"}
            onClick={() => setTab("proxy")}
          >
            代理与 Mihomo
          </button>
          <button
            type="button"
            className={tab === "desktop" ? "tab-btn active" : "tab-btn"}
            onClick={() => setTab("desktop")}
          >
            桌面与菜单栏
          </button>
        </div>

        <form className="settings-form" onSubmit={handleSubmit}>
          {tab === "alerts" && (
            <div className="settings-group">
              <div className="settings-grid">
                <label className="field">
                  <span>单应用分钟阈值 (MB/分)</span>
                  <input
                    type="number"
                    min={1}
                    value={draft.app_threshold_mb}
                    onChange={(e) =>
                      setDraft({ ...draft, app_threshold_mb: Number(e.target.value) })
                    }
                  />
                </label>
                <label className="field">
                  <span>息屏后台告警阈值 (MB/分)</span>
                  <input
                    type="number"
                    min={1}
                    value={draft.idle_threshold_mb}
                    onChange={(e) =>
                      setDraft({ ...draft, idle_threshold_mb: Number(e.target.value) })
                    }
                  />
                </label>
              </div>
              <label className="field">
                <span>告警白名单应用（英文逗号分隔）</span>
                <input
                  type="text"
                  value={draft.whitelist_apps}
                  onChange={(e) => setDraft({ ...draft, whitelist_apps: e.target.value })}
                  placeholder="例如: OneDrive.app,Backup.app"
                />
              </label>
            </div>
          )}

          {tab === "proxy" && (
            <div className="settings-group">
              <label className="field">
                <span>Mihomo 控制器地址（留空自动直连 Clash Verge Unix Socket）</span>
                <input
                  type="text"
                  value={draft.mihomo_api}
                  onChange={(e) => setDraft({ ...draft, mihomo_api: e.target.value })}
                  placeholder="默认自动探测 verge-mihomo.sock / localhost:9097"
                />
              </label>
              <div className="settings-grid">
                <label className="field">
                  <span>控制器 Secret（可选）</span>
                  <input
                    type="password"
                    value={draft.mihomo_secret}
                    onChange={(e) => setDraft({ ...draft, mihomo_secret: e.target.value })}
                    placeholder="未设置可留空"
                  />
                </label>
                <label className="field">
                  <span>本地代理端口过滤（可选）</span>
                  <input
                    type="text"
                    value={proxyPortStr}
                    onChange={(e) => setProxyPortStr(e.target.value)}
                    placeholder="例如 7897，留空监控全部 lo0"
                  />
                </label>
              </div>
            </div>
          )}

          {tab === "desktop" && (
            <div className="settings-group">
              <div className="tray-preview-bar">
                <span className="muted">菜单栏实时预览</span>
                <span className="tray-preview-pill">
                  <span className="tray-preview-dot" />
                  {currentPreview ? (
                    <span className="mono">{currentPreview}</span>
                  ) : (
                    <span className="muted">仅图标</span>
                  )}
                </span>
              </div>

              <div className="settings-grid">
                <label className="field">
                  <span>菜单栏显示内容（也可右键托盘直切）</span>
                  <select
                    value={effectiveMode}
                    onChange={(e) =>
                      handleModeChange(e.target.value as TrayDisplayMode)
                    }
                  >
                    {TRAY_MODE_OPTIONS.map((o) => (
                      <option key={o.value} value={o.value}>
                        {o.label}
                      </option>
                    ))}
                  </select>
                </label>

                <label className="field">
                  <span>菜单栏统计周期</span>
                  <select
                    value={draft.tray_window || "today"}
                    disabled={windowDisabled}
                    onChange={(e) =>
                      setDraft({
                        ...draft,
                        tray_window: e.target.value as TrayWindowMode,
                      })
                    }
                  >
                    {TRAY_WINDOW_OPTIONS.map((o) => (
                      <option key={o.value} value={o.value}>
                        {o.label}
                      </option>
                    ))}
                  </select>
                </label>
              </div>

              <label className="toggle-row">
                <input
                  type="checkbox"
                  checked={draft.minimize_to_tray}
                  onChange={(e) =>
                    setDraft({ ...draft, minimize_to_tray: e.target.checked })
                  }
                />
                <span>点击窗口红叉时最小化到顶部菜单栏托盘（保持后台通知）</span>
              </label>
              <label
                className="toggle-row"
                style={{
                  paddingLeft: 22,
                  opacity: draft.minimize_to_tray ? 1 : 0.5,
                }}
              >
                <input
                  type="checkbox"
                  disabled={!draft.minimize_to_tray}
                  checked={draft.hide_dock_on_close}
                  onChange={(e) =>
                    setDraft({ ...draft, hide_dock_on_close: e.target.checked })
                  }
                />
                <span>隐藏到托盘时同时隐藏 macOS 程序坞 (Dock) 图标，仅保留菜单栏图标</span>
              </label>
              <label className="toggle-row">
                <input
                  type="checkbox"
                  checked={draft.launch_at_login}
                  onChange={(e) =>
                    setDraft({ ...draft, launch_at_login: e.target.checked })
                  }
                />
                <span>登录 macOS 时自动启动 Traffic Monitor</span>
              </label>
            </div>
          )}

          <div className="modal-footer">
            <button type="button" className="btn secondary" onClick={onClose}>
              取消
            </button>
            <button type="submit" className="btn" disabled={saving}>
              {saving ? "保存中..." : "保存设置"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
