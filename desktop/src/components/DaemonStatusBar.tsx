import { useEffect, useState } from "react";
import type { AppSettings, DaemonStatus } from "../types";
import { formatBytes } from "../utils";

interface Props {
  status: DaemonStatus | null;
  settings: AppSettings;
  busy: boolean;
  onStart: (
    proxyPort: number | null,
    appThresholdMb: number | null,
    mihomoApi: string | null,
    mihomoSecret: string | null
  ) => void;
  onStop: () => void;
  onToggleTouchId: (enable: boolean) => void;
}

function formatLastFlush(ts: number | null): string {
  if (!ts) return "暂无落盘";
  const d = new Date(ts * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export function DaemonStatusBar({
  status,
  settings,
  busy,
  onStart,
  onStop,
  onToggleTouchId,
}: Props) {
  const [proxyPortText, setProxyPortText] = useState<string>("");
  const [thresholdText, setThresholdText] = useState<string>("50");
  const [mihomoApiText, setMihomoApiText] = useState<string>("");
  const [mihomoSecretText, setMihomoSecretText] = useState<string>("");
  const [showLogs, setShowLogs] = useState<boolean>(false);

  useEffect(() => {
    setProxyPortText(settings.proxy_port ? String(settings.proxy_port) : "");
    setThresholdText(String(settings.app_threshold_mb || 50));
    setMihomoApiText(settings.mihomo_api || "");
    setMihomoSecretText(settings.mihomo_secret || "");
  }, [settings]);

  const running = status?.running ?? false;
  const touchIdAvailable = status?.touchid_available ?? false;
  const touchIdEnabled = status?.touchid_enabled ?? false;

  const handleStartClick = () => {
    const portNum = Number(proxyPortText.trim());
    const threshNum = Number(thresholdText.trim());
    onStart(
      Number.isInteger(portNum) && portNum > 0 && portNum <= 65535 ? portNum : null,
      Number.isFinite(threshNum) && threshNum > 0 ? Math.floor(threshNum) : null,
      mihomoApiText.trim() || null,
      mihomoSecretText.trim() || null
    );
  };

  return (
    <section className="card daemon-bar">
      <div className="daemon-row">
        <div className="daemon-info">
          <span className={running ? "status-dot online" : "status-dot offline"} />
          <strong>{running ? "后台采集中" : "后台守护进程未运行"}</strong>
          {running && status && (
            <span className="daemon-metrics">
              <span>PID {status.pid}</span>
              {status.cpu_percent !== null && <span>CPU {status.cpu_percent.toFixed(1)}%</span>}
              {status.mem_mb !== null && <span>内存 {status.mem_mb.toFixed(1)} MB</span>}
              {status.uptime_str && <span>已运行 {status.uptime_str}</span>}
              <span>库体积 {formatBytes(status.db_size_bytes)}</span>
              <span>最近落盘 {formatLastFlush(status.last_modified_ts)}</span>
            </span>
          )}
          {!running && status && !status.binary_exists && (
            <span className="muted">
              未检测到编译产物（请先在 daemon 目录执行 cargo build --release）
            </span>
          )}
        </div>

        <div className="daemon-actions">
          {!running && (
            <>
              <input
                className="mini-input"
                value={mihomoApiText}
                onChange={(e) => setMihomoApiText(e.target.value)}
                placeholder="Mihomo API(默认自动探测)"
                title="留空自动探测 Clash Verge Unix Socket / 9097 / 9090"
              />
              <input
                className="mini-input narrow"
                type="password"
                value={mihomoSecretText}
                onChange={(e) => setMihomoSecretText(e.target.value)}
                placeholder="Secret(可选)"
                title="外部控制器访问密钥（未设置可留空）"
              />
              <input
                className="mini-input narrow"
                value={proxyPortText}
                onChange={(e) => setProxyPortText(e.target.value)}
                placeholder="代理端口"
                title="可选，例如 7897，仅统计发往该端口的 lo0 流量"
              />
              <input
                className="mini-input narrow"
                value={thresholdText}
                onChange={(e) => setThresholdText(e.target.value)}
                placeholder="阈值MB/分"
                title="单应用每分钟告警阈值（MB）"
              />
              <button
                className="btn start-btn"
                onClick={handleStartClick}
                disabled={busy || (status !== null && !status.binary_exists)}
              >
                {busy
                  ? touchIdEnabled
                    ? "等待指纹验证..."
                    : "授权启动中..."
                  : touchIdEnabled
                    ? "指纹启动采集"
                    : "启动真实采集"}
              </button>
            </>
          )}
          {running && (
            <button className="btn stop-btn" onClick={onStop} disabled={busy}>
              {busy
                ? touchIdEnabled
                  ? "等待指纹验证..."
                  : "正在停止..."
                : touchIdEnabled
                  ? "指纹停止采集"
                  : "停止采集"}
            </button>
          )}
          {(touchIdAvailable || touchIdEnabled) && (
            <button
              className="btn secondary"
              onClick={() => onToggleTouchId(!touchIdEnabled)}
              disabled={busy}
              title={
                touchIdEnabled
                  ? "已启用 Touch ID，点击可关闭并移除本地受控提权配置"
                  : "一次性输入密码配置后，后续启停采集只需按指纹验证"
              }
            >
              {touchIdEnabled ? "Touch ID 已启用" : "启用指纹验证"}
            </button>
          )}
          <button
            className="btn secondary"
            onClick={() => setShowLogs((v) => !v)}
          >
            {showLogs ? "隐藏日志" : "运行日志"}
          </button>
        </div>
      </div>

      {showLogs && (
        <pre className="daemon-logs">
          {status?.recent_logs && status.recent_logs.length > 0
            ? status.recent_logs.join("\n")
            : "(暂无守护进程日志，点击「启动真实采集」后将在此实时显示 Mihomo 连接状态与告警)"}
        </pre>
      )}
    </section>
  );
}
