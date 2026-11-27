import type { AlertItem } from "../types";
import { formatBytes } from "../utils";

interface Props {
  alerts: AlertItem[];
  onLocate: (alert: AlertItem) => void;
  onAck: (id: number) => void;
  onAckAll: () => void;
  onTestNotify: () => void;
  onClose: () => void;
}

function ruleLabel(rule: string): { text: string; cls: string } {
  switch (rule) {
    case "threshold":
      return { text: "阈值超限", cls: "badge-danger" };
    case "spike":
      return { text: "基线突增", cls: "badge-warn" };
    case "idle_bg":
      return { text: "息屏后台", cls: "badge-purple" };
    default:
      return { text: rule, cls: "badge-info" };
  }
}

function formatDetailSummary(alert: AlertItem): string {
  try {
    const obj = JSON.parse(alert.detail_json || "{}");
    if (alert.rule_type === "spike" && obj.ratio) {
      return `高于 7 天均值 ${obj.ratio} 倍（基线 ${formatBytes(Number(obj.baseline_per_min || 0))}/分）`;
    }
    if (alert.rule_type === "idle_bg" && obj.idle_secs) {
      const mins = Math.round(Number(obj.idle_secs) / 60);
      return `系统空闲 ${mins} 分钟期间持续后台消耗`;
    }
    if (alert.rule_type === "threshold" && obj.threshold) {
      return `超过单分钟阈值 ${formatBytes(Number(obj.threshold))}`;
    }
  } catch {
    // ignore parse failure
  }
  return alert.detail_json || "";
}

function formatAlertTime(ts: number): string {
  const d = new Date(ts * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

export function AlertCenter({
  alerts,
  onLocate,
  onAck,
  onAckAll,
  onTestNotify,
  onClose,
}: Props) {
  const unackedCount = alerts.filter((a) => !a.acked).length;

  return (
    <div className="drawer-backdrop" onClick={onClose}>
      <aside className="drawer-panel" onClick={(e) => e.stopPropagation()}>
        <div className="drawer-header">
          <div>
            <h2>异常流量告警（未读 {unackedCount}）</h2>
            <span className="muted">点击「定位明细」可直达异常前后 15 分钟</span>
          </div>
          <button className="btn secondary" onClick={onClose}>
            关闭
          </button>
        </div>

        <div className="drawer-toolbar">
          <button className="btn secondary" onClick={onTestNotify}>
            测试系统通知
          </button>
          <button
            className="btn secondary"
            onClick={onAckAll}
            disabled={unackedCount === 0}
          >
            全部标为已读
          </button>
        </div>

        <div className="drawer-body">
          {alerts.length === 0 ? (
            <div className="empty-state">暂无异常流量告警记录。</div>
          ) : (
            <div className="alert-list">
              {alerts.map((a) => {
                const rl = ruleLabel(a.rule_type);
                return (
                  <div
                    key={a.id}
                    className={a.acked ? "alert-item acked" : "alert-item unread"}
                  >
                    <div className="alert-main">
                      <div className="alert-title-row">
                        <span className={`rule-badge ${rl.cls}`}>{rl.text}</span>
                        <strong>{a.app_name}</strong>
                        <span className="alert-metric">{formatBytes(a.metric_val)}/分</span>
                      </div>
                      {a.domain && <div className="mono muted alert-domain">{a.domain}</div>}
                      <div className="alert-desc">
                        {formatDetailSummary(a)} · {formatAlertTime(a.triggered_at)}
                      </div>
                    </div>

                    <div className="alert-actions">
                      <button
                        className="btn"
                        onClick={() => {
                          onLocate(a);
                          onClose();
                        }}
                      >
                        定位
                      </button>
                      {!a.acked && (
                        <button className="btn secondary" onClick={() => onAck(a.id)}>
                          已读
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          )}
        </div>
      </aside>
    </div>
  );
}
