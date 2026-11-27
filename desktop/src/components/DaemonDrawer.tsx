import { useEffect, useState } from "react";
import type { DaemonStatus } from "../types";
import { formatBytes } from "../utils";

interface Props {
  status: DaemonStatus | null;
  dbPath: string;
  autoRefresh: boolean;
  busy: boolean;
  onApplyDbPath: (nextPath: string) => void;
  onToggleAutoRefresh: (next: boolean) => void;
  onSeedDemo: () => void;
  onStart: () => void;
  onStop: () => void;
  onToggleTouchId: (enable: boolean) => void;
  onClose: () => void;
}

function formatLastFlush(ts: number | null): string {
  if (!ts) return "暂无落盘";
  const d = new Date(ts * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export function DaemonDrawer({
  status,
  dbPath,
  autoRefresh,
  busy,
  onApplyDbPath,
  onToggleAutoRefresh,
  onSeedDemo,
  onStart,
  onStop,
  onToggleTouchId,
  onClose,
}: Props) {
  const [draftPath, setDraftPath] = useState(dbPath);

  useEffect(() => {
    setDraftPath(dbPath);
  }, [dbPath]);

  const running = status?.running ?? false;
  const touchIdAvailable = status?.touchid_available ?? false;
  const touchIdEnabled = status?.touchid_enabled ?? false;

  return (
    <div className="drawer-backdrop" onClick={onClose}>
      <aside className="drawer-panel" onClick={(e) => e.stopPropagation()}>
        <div className="drawer-header">
          <div>
            <h2>采集引擎与数据管理</h2>
            <span className="muted">守护进程监控、Touch ID 授权、数据源与运行日志</span>
          </div>
          <button className="btn secondary" onClick={onClose}>
            关闭
          </button>
        </div>

        <div className="drawer-body">
          {/* 1. Daemon runtime card */}
          <section className="sub-card">
            <div className="sub-card-head">
              <div className="status-title">
                <span className={running ? "status-dot online" : "status-dot offline"} />
                <strong>{running ? "后台守护进程运行中" : "后台守护进程未运行"}</strong>
              </div>
              {running ? (
                <button className="btn stop-btn" onClick={onStop} disabled={busy}>
                  {busy ? "正在停止..." : touchIdEnabled ? "指纹停止采集" : "停止采集"}
                </button>
              ) : (
                <button
                  className="btn start-btn"
                  onClick={onStart}
                  disabled={busy || (status !== null && !status.binary_exists)}
                >
                  {busy ? "启动中..." : touchIdEnabled ? "指纹启动采集" : "启动真实采集"}
                </button>
              )}
            </div>

            {status && !status.binary_exists && (
              <p className="warn-note">
                未找到已编译的守护进程二进制文件，请先在 <code>daemon</code> 目录执行{" "}
                <code>cargo build --release</code>。
              </p>
            )}

            <div className="metric-grid">
              <div className="metric-cell">
                <span className="metric-k">PID</span>
                <strong className="metric-v">{running && status?.pid ? status.pid : "—"}</strong>
              </div>
              <div className="metric-cell">
                <span className="metric-k">CPU 占用</span>
                <strong className="metric-v">
                  {running && status?.cpu_percent !== null && status?.cpu_percent !== undefined
                    ? `${status.cpu_percent.toFixed(1)}%`
                    : "—"}
                </strong>
              </div>
              <div className="metric-cell">
                <span className="metric-k">内存占用</span>
                <strong className="metric-v">
                  {running && status?.mem_mb !== null && status?.mem_mb !== undefined
                    ? `${status.mem_mb.toFixed(1)} MB`
                    : "—"}
                </strong>
              </div>
              <div className="metric-cell">
                <span className="metric-k">运行时长</span>
                <strong className="metric-v">{running && status?.uptime_str ? status.uptime_str : "—"}</strong>
              </div>
              <div className="metric-cell">
                <span className="metric-k">数据库体积</span>
                <strong className="metric-v">
                  {status ? formatBytes(status.db_size_bytes) : "—"}
                </strong>
              </div>
              <div className="metric-cell">
                <span className="metric-k">最近落盘</span>
                <strong className="metric-v">
                  {formatLastFlush(status?.last_modified_ts ?? null)}
                </strong>
              </div>
            </div>
          </section>

          {/* 2. Touch ID card */}
          {(touchIdAvailable || touchIdEnabled) && (
            <section className="sub-card">
              <div className="sub-card-head">
                <div className="touchid-lead">
                  <span className="touchid-icon" aria-hidden="true">
                    <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                      <path d="M12 10a2 2 0 0 0-2 2c0 1.02-.1 2.51-.26 4" />
                      <path d="M14 13.12c0 2.38 0 6.38-1 8.88" />
                      <path d="M17.29 21.02c.12-.6.43-2.3.5-3.02" />
                      <path d="M2 12a10 10 0 0 1 18-6" />
                      <path d="M2 16h.01" />
                      <path d="M21.8 16c.2-2 .131-5.354 0-6" />
                      <path d="M5 19.5C5.5 18 6 15 6 12a6 6 0 0 1 .34-2" />
                      <path d="M8.65 22c.21-.66.45-1.32.57-2" />
                      <path d="M9 6.8a6 6 0 0 1 9 5.2v2" />
                    </svg>
                  </span>
                  <div>
                    <strong>Touch ID 指纹授权</strong>
                    <div className="muted">
                      {touchIdEnabled
                        ? "已启用，启停采集时可直接按指纹验证"
                        : "一次性输入密码配置后，后续启停无需反复输密码"}
                    </div>
                  </div>
                </div>
                <button
                  className={touchIdEnabled ? "btn secondary" : "btn"}
                  onClick={() => onToggleTouchId(!touchIdEnabled)}
                  disabled={busy}
                >
                  {touchIdEnabled ? "关闭指纹" : "启用指纹"}
                </button>
              </div>
            </section>
          )}

          {/* 3. Data source & refresh */}
          <section className="sub-card">
            <div className="sub-card-title">数据源与刷新</div>
            <div className="inline-form">
              <input
                className="full-input"
                value={draftPath}
                onChange={(e) => setDraftPath(e.target.value)}
                placeholder="SQLite 路径，如 ~/.traffic-monitor/traffic.db"
              />
              <button
                className="btn secondary"
                onClick={() => onApplyDbPath(draftPath.trim())}
              >
                切换
              </button>
            </div>
            <div className="sub-actions-row">
              <label className="toggle-row">
                <input
                  type="checkbox"
                  checked={autoRefresh}
                  onChange={(e) => onToggleAutoRefresh(e.target.checked)}
                />
                <span>每 5 秒自动刷新数据与告警</span>
              </label>
              <button className="btn secondary" onClick={onSeedDemo}>
                加载演示数据
              </button>
            </div>
          </section>

          {/* 4. Live daemon logs */}
          <section className="sub-card">
            <div className="sub-card-title">守护进程运行日志</div>
            <pre className="daemon-logs">
              {status?.recent_logs && status.recent_logs.length > 0
                ? status.recent_logs.join("\n")
                : "(暂无日志，启动真实采集后将在此显示 Mihomo 连接状态与实时告警)"}
            </pre>
          </section>
        </div>
      </aside>
    </div>
  );
}
