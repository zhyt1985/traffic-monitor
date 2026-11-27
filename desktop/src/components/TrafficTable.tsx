import type { GroupBy, TrafficStatRow } from "../types";
import { formatBytes } from "../utils";

interface Props {
  groupBy: GroupBy;
  rows: TrafficStatRow[];
  totalBytes: number;
  onDrillApp: (appName: string) => void;
  onDrillDomain: (domain: string) => void;
}

const AVATAR_PALETTE = [
  { bg: "rgba(37, 99, 235, 0.14)", fg: "#2563eb" },
  { bg: "rgba(16, 185, 129, 0.14)", fg: "#059669" },
  { bg: "rgba(139, 92, 246, 0.14)", fg: "#7c3aed" },
  { bg: "rgba(245, 158, 11, 0.16)", fg: "#d97706" },
  { bg: "rgba(236, 72, 153, 0.14)", fg: "#db2777" },
  { bg: "rgba(14, 165, 233, 0.14)", fg: "#0284c7" },
];

function getAppBadge(appName: string): { label: string; bg: string; fg: string } {
  const low = appName.toLowerCase();
  if (low.includes("onedrive")) {
    return { label: "OD", bg: "rgba(14, 165, 233, 0.16)", fg: "#0284c7" };
  }
  if (low.includes("chatgpt") || low.includes("codex")) {
    return { label: "AI", bg: "rgba(16, 185, 129, 0.16)", fg: "#059669" };
  }
  if (low.includes("gemini")) {
    return { label: "G", bg: "rgba(99, 102, 241, 0.16)", fg: "#4f46e5" };
  }
  if (low.includes("chrome")) {
    return { label: "Ch", bg: "rgba(234, 179, 8, 0.18)", fg: "#ca8a04" };
  }
  if (low.includes("tencent") || low.includes("腾讯") || low.includes("企业微信") || low.includes("wechat")) {
    return { label: "腾", bg: "rgba(37, 99, 235, 0.15)", fg: "#2563eb" };
  }
  if (low.includes("元宝")) {
    return { label: "元", bg: "rgba(236, 72, 153, 0.15)", fg: "#db2777" };
  }
  if (low.includes("node") || low.includes("npm")) {
    return { label: "JS", bg: "rgba(22, 163, 74, 0.15)", fg: "#16a34a" };
  }

  let hash = 0;
  for (let i = 0; i < appName.length; i++) {
    hash = (hash * 31 + appName.charCodeAt(i)) >>> 0;
  }
  const color = AVATAR_PALETTE[hash % AVATAR_PALETTE.length];
  const clean = appName.replace(/\.app$/i, "").replace(/^</, "");
  const label = clean.slice(0, 1).toUpperCase() || "?";
  return { label, bg: color.bg, fg: color.fg };
}

export function TrafficTable({
  groupBy,
  rows,
  totalBytes,
  onDrillApp,
  onDrillDomain,
}: Props) {
  if (rows.length === 0) {
    return <div className="empty-state">当前时间范围与筛选条件下暂无流量记录。</div>;
  }

  return (
    <div className="table-wrap">
      <table className="traffic-table">
        <thead>
          <tr>
            {groupBy !== "domain" && <th>应用 / 进程</th>}
            {groupBy !== "app" && <th>域名 / 目标</th>}
            <th className="num">VPN 套餐 (Proxy)</th>
            <th className="num">直连 (DIRECT)</th>
            <th className="num">VPN / TUN</th>
            <th className="num">本地代理</th>
            <th className="num">下行 / 上行</th>
            <th className="num">总计 / 占比</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((r, idx) => {
            const pct = totalBytes > 0 ? (r.total_bytes / totalBytes) * 100 : 0;
            const badge = getAppBadge(r.app_name);
            const isProxyDominant = r.proxy_bytes > 0 && r.proxy_bytes >= r.direct_bytes;

            return (
              <tr key={`${r.app_name}-${r.proc_name}-${r.domain}-${idx}`}>
                {groupBy !== "domain" && (
                  <td>
                    <div className="app-cell">
                      <span
                        className="app-avatar"
                        style={{ backgroundColor: badge.bg, color: badge.fg }}
                      >
                        {badge.label}
                      </span>
                      <div className="app-meta">
                        <button
                          className="link-btn"
                          title="点击下钻查看该软件访问的全部域名"
                          onClick={() => onDrillApp(r.app_name)}
                        >
                          {r.app_name}
                        </button>
                        {groupBy === "detail" &&
                          r.proc_name !== "*" &&
                          r.proc_name !== r.app_name && (
                            <span className="sub-label">{r.proc_name}</span>
                          )}
                      </div>
                    </div>
                  </td>
                )}
                {groupBy !== "app" && (
                  <td className="mono">
                    <button
                      className="link-btn mono"
                      title="点击反向查看访问该域名的所有软件"
                      onClick={() => onDrillDomain(r.domain)}
                    >
                      {r.domain}
                    </button>
                    {r.is_fake_ip && <span className="badge fake-ip">Fake-IP</span>}
                  </td>
                )}
                <td className={r.proxy_bytes > 0 ? "num proxy-hot" : "num muted"}>
                  {formatBytes(r.proxy_bytes)}
                </td>
                <td className={r.direct_bytes > 0 ? "num direct-ok" : "num muted"}>
                  {formatBytes(r.direct_bytes)}
                </td>
                <td className="num muted">{formatBytes(r.vpn_bytes)}</td>
                <td className="num muted">{formatBytes(r.loop_bytes)}</td>
                <td className="num muted">
                  {formatBytes(r.rx_bytes)} / {formatBytes(r.tx_bytes)}
                </td>
                <td className="num total-cell">
                  <div className="total-val">
                    <span>{formatBytes(r.total_bytes)}</span>
                    <span className="pct">{pct.toFixed(1)}%</span>
                  </div>
                  <div className="bar-track">
                    <div
                      className={isProxyDominant ? "bar-fill hot" : "bar-fill"}
                      style={{ width: `${Math.min(100, pct)}%` }}
                    />
                  </div>
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
