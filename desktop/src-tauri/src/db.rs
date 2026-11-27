use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const SCHEMA_SQL: &str = include_str!("../../../daemon/sql/schema.sql");
const ROUTE_1M_MAX_SPAN: i64 = 48 * 3_600;
const ROUTE_1H_MAX_SPAN: i64 = 30 * 86_400;

#[derive(Debug, Clone, Deserialize)]
pub struct QueryRequest {
    pub db_path: String,
    pub start_ts: i64,
    pub end_ts: i64,
    pub group_by: String, // "app" | "domain" | "detail"
    pub app_filter: Option<String>,
    pub domain_filter: Option<String>,
    pub iface_kind: Option<i64>, // None=all, 0=PHYS, 1=VPN, 2=LOOP
    pub only_fake_ip: bool,
    #[serde(default)]
    pub only_proxy_node: bool,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrafficStatRow {
    pub app_name: String,
    pub proc_name: String,
    pub domain: String,
    pub is_fake_ip: bool,
    pub phys_bytes: u64,
    pub vpn_bytes: u64,
    pub loop_bytes: u64,
    pub proxy_bytes: u64,
    pub direct_bytes: u64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub total_bytes: u64,
    pub pkts: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct TimeSeriesPoint {
    pub ts: i64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub phys_bytes: u64,
    pub vpn_bytes: u64,
    pub loop_bytes: u64,
    pub proxy_bytes: u64,
    pub direct_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct WireSummary {
    pub phys_rx_bytes: u64,
    pub phys_tx_bytes: u64,
    pub proxy_fwd_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct QueryResponse {
    pub granularity: String,
    pub start_ts: i64,
    pub end_ts: i64,
    pub app_total_bytes: u64,
    pub app_phys_bytes: u64,
    pub app_vpn_bytes: u64,
    pub app_loop_bytes: u64,
    pub app_proxy_bytes: u64,
    pub app_direct_bytes: u64,
    pub wire_summary: WireSummary,
    pub rows: Vec<TrafficStatRow>,
    pub series: Vec<TimeSeriesPoint>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AlertItem {
    pub id: i64,
    pub triggered_at: i64,
    pub rule_type: String,
    pub app_name: String,
    pub domain: Option<String>,
    pub metric_val: u64,
    pub detail_json: String,
    pub acked: bool,
}

fn has_column(conn: &Connection, table: &str, col: &str) -> bool {
    let sql = format!("PRAGMA table_info({})", table);
    let Ok(mut stmt) = conn.prepare(&sql) else {
        return false;
    };
    let Ok(iter) = stmt.query_map([], |r| r.get::<_, String>(1)) else {
        return false;
    };
    for c in iter.flatten() {
        if c == col {
            return true;
        }
    }
    false
}

pub fn query_sqlite(req: &QueryRequest) -> Result<QueryResponse, String> {
    let path = Path::new(&req.db_path);
    if !path.exists() {
        return Err(format!("数据库文件不存在: {}", req.db_path));
    }

    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| format!("打开数据库失败: {}", e))?;

    let span = (req.end_ts - req.start_ts).max(0);
    let (table, ts_col, has_proc, granularity) = if span <= ROUTE_1M_MAX_SPAN {
        ("traffic_1m", "ts_min", true, "1m")
    } else if span <= ROUTE_1H_MAX_SPAN {
        ("traffic_1h", "ts_hour", false, "1h")
    } else {
        ("traffic_1d", "ts_day", false, "1d")
    };

    let has_route_cols = has_column(&conn, table, "proxy_bytes");
    let proxy_expr = if has_route_cols {
        "SUM(t.proxy_bytes)"
    } else {
        "0"
    };
    let direct_expr = if has_route_cols {
        "SUM(t.direct_bytes)"
    } else {
        "0"
    };
    let proxy_filter_clause = if has_route_cols {
        "AND (?7 = 0 OR t.proxy_bytes > 0)"
    } else {
        "AND (?7 = 0 OR 0 = 1)"
    };
    let order_col = if req.only_proxy_node && has_route_cols {
        "proxy_bytes"
    } else {
        "total_bytes"
    };

    let (select_cols, group_cols) = match req.group_by.as_str() {
        "domain" => ("'*' AS app_name, '*' AS proc_name, t.domain", "t.domain"),
        "detail" => {
            if has_proc {
                (
                    "a.app_name, t.proc_name, t.domain",
                    "a.app_name, t.proc_name, t.domain",
                )
            } else {
                ("a.app_name, '*' AS proc_name, t.domain", "a.app_name, t.domain")
            }
        }
        _ => ("a.app_name, '*' AS proc_name, '*' AS domain", "a.app_name"),
    };

    let app_like = req
        .app_filter
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!("%{}%", s.trim()))
        .unwrap_or_default();
    let dom_like = req
        .domain_filter
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!("%{}%", s.trim()))
        .unwrap_or_default();
    let iface_opt = req.iface_kind.unwrap_or(-1);
    let fake_opt = if req.only_fake_ip { 1i64 } else { 0i64 };
    let proxy_opt = if req.only_proxy_node { 1i64 } else { 0i64 };
    let limit = req.limit.unwrap_or(100).max(1) as i64;

    let sql = format!(
        "SELECT
            {select_cols},
            MAX(t.is_fake_ip) AS is_fake_ip,
            SUM(CASE WHEN t.iface_kind = 0 THEN t.rx_bytes + t.tx_bytes ELSE 0 END) AS phys_bytes,
            SUM(CASE WHEN t.iface_kind = 1 THEN t.rx_bytes + t.tx_bytes ELSE 0 END) AS vpn_bytes,
            SUM(CASE WHEN t.iface_kind = 2 THEN t.rx_bytes + t.tx_bytes ELSE 0 END) AS loop_bytes,
            {proxy_expr} AS proxy_bytes,
            {direct_expr} AS direct_bytes,
            SUM(t.rx_bytes) AS rx_bytes,
            SUM(t.tx_bytes) AS tx_bytes,
            SUM(t.rx_bytes + t.tx_bytes) AS total_bytes,
            SUM(t.pkts) AS pkts
         FROM {table} t
         JOIN apps a ON a.id = t.app_id
         WHERE t.{ts_col} >= ?1 AND t.{ts_col} <= ?2
           AND (?3 = '' OR a.app_name LIKE ?3)
           AND (?4 = '' OR t.domain LIKE ?4)
           AND (?5 = -1 OR t.iface_kind = ?5)
           AND (?6 = 0 OR t.is_fake_ip = 1)
           {proxy_filter_clause}
         GROUP BY {group_cols}
         ORDER BY {order_col} DESC
         LIMIT ?8"
    );

    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let iter = stmt
        .query_map(
            params![
                req.start_ts,
                req.end_ts,
                app_like,
                dom_like,
                iface_opt,
                fake_opt,
                proxy_opt,
                limit
            ],
            |r| {
                Ok(TrafficStatRow {
                    app_name: r.get(0)?,
                    proc_name: r.get(1)?,
                    domain: r.get(2)?,
                    is_fake_ip: r.get::<_, i64>(3)? != 0,
                    phys_bytes: r.get::<_, i64>(4)? as u64,
                    vpn_bytes: r.get::<_, i64>(5)? as u64,
                    loop_bytes: r.get::<_, i64>(6)? as u64,
                    proxy_bytes: r.get::<_, i64>(7)? as u64,
                    direct_bytes: r.get::<_, i64>(8)? as u64,
                    rx_bytes: r.get::<_, i64>(9)? as u64,
                    tx_bytes: r.get::<_, i64>(10)? as u64,
                    total_bytes: r.get::<_, i64>(11)? as u64,
                    pkts: r.get::<_, i64>(12)? as u64,
                })
            },
        )
        .map_err(|e| e.to_string())?;

    let mut rows = Vec::new();
    let mut app_total_bytes = 0u64;
    let mut app_phys_bytes = 0u64;
    let mut app_vpn_bytes = 0u64;
    let mut app_loop_bytes = 0u64;
    let mut app_proxy_bytes = 0u64;
    let mut app_direct_bytes = 0u64;
    for row in iter {
        let r = row.map_err(|e| e.to_string())?;
        app_total_bytes += r.total_bytes;
        app_phys_bytes += r.phys_bytes;
        app_vpn_bytes += r.vpn_bytes;
        app_loop_bytes += r.loop_bytes;
        app_proxy_bytes += r.proxy_bytes;
        app_direct_bytes += r.direct_bytes;
        rows.push(r);
    }

    let series_sql = format!(
        "SELECT
            t.{ts_col} AS ts,
            SUM(t.rx_bytes) AS rx_bytes,
            SUM(t.tx_bytes) AS tx_bytes,
            SUM(CASE WHEN t.iface_kind = 0 THEN t.rx_bytes + t.tx_bytes ELSE 0 END) AS phys_bytes,
            SUM(CASE WHEN t.iface_kind = 1 THEN t.rx_bytes + t.tx_bytes ELSE 0 END) AS vpn_bytes,
            SUM(CASE WHEN t.iface_kind = 2 THEN t.rx_bytes + t.tx_bytes ELSE 0 END) AS loop_bytes,
            {proxy_expr} AS proxy_bytes,
            {direct_expr} AS direct_bytes
         FROM {table} t
         JOIN apps a ON a.id = t.app_id
         WHERE t.{ts_col} >= ?1 AND t.{ts_col} <= ?2
           AND (?3 = '' OR a.app_name LIKE ?3)
           AND (?4 = '' OR t.domain LIKE ?4)
           AND (?5 = -1 OR t.iface_kind = ?5)
           AND (?6 = 0 OR t.is_fake_ip = 1)
           {proxy_filter_clause}
         GROUP BY t.{ts_col}
         ORDER BY t.{ts_col} ASC"
    );

    let mut s_stmt = conn.prepare(&series_sql).map_err(|e| e.to_string())?;
    let s_iter = s_stmt
        .query_map(
            params![
                req.start_ts,
                req.end_ts,
                app_like,
                dom_like,
                iface_opt,
                fake_opt,
                proxy_opt
            ],
            |r| {
                Ok(TimeSeriesPoint {
                    ts: r.get(0)?,
                    rx_bytes: r.get::<_, i64>(1)? as u64,
                    tx_bytes: r.get::<_, i64>(2)? as u64,
                    phys_bytes: r.get::<_, i64>(3)? as u64,
                    vpn_bytes: r.get::<_, i64>(4)? as u64,
                    loop_bytes: r.get::<_, i64>(5)? as u64,
                    proxy_bytes: r.get::<_, i64>(6)? as u64,
                    direct_bytes: r.get::<_, i64>(7)? as u64,
                })
            },
        )
        .map_err(|e| e.to_string())?;

    let mut series = Vec::new();
    for p in s_iter {
        series.push(p.map_err(|e| e.to_string())?);
    }

    let wire_summary = conn
        .query_row(
            "SELECT
                COALESCE(SUM(phys_rx_bytes), 0),
                COALESCE(SUM(phys_tx_bytes), 0),
                COALESCE(SUM(proxy_fwd_bytes), 0)
             FROM traffic_wire_1m
             WHERE ts_min >= ?1 AND ts_min <= ?2",
            params![req.start_ts, req.end_ts],
            |r| {
                Ok(WireSummary {
                    phys_rx_bytes: r.get::<_, i64>(0)? as u64,
                    phys_tx_bytes: r.get::<_, i64>(1)? as u64,
                    proxy_fwd_bytes: r.get::<_, i64>(2)? as u64,
                })
            },
        )
        .unwrap_or(WireSummary {
            phys_rx_bytes: 0,
            phys_tx_bytes: 0,
            proxy_fwd_bytes: 0,
        });

    Ok(QueryResponse {
        granularity: granularity.to_string(),
        start_ts: req.start_ts,
        end_ts: req.end_ts,
        app_total_bytes,
        app_phys_bytes,
        app_vpn_bytes,
        app_loop_bytes,
        app_proxy_bytes,
        app_direct_bytes,
        wire_summary,
        rows,
        series,
    })
}

pub fn list_alerts_sqlite(
    db_path: &str,
    only_unacked: bool,
    limit: usize,
) -> Result<Vec<AlertItem>, String> {
    let path = Path::new(db_path);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare(
            "SELECT e.id, e.triggered_at, e.rule_type, COALESCE(a.app_name, '<host>'),
                    e.domain, e.metric_val, e.detail_json, e.acked
             FROM alert_events e
             LEFT JOIN apps a ON a.id = e.app_id
             WHERE (?1 = 0 OR e.acked = 0)
             ORDER BY e.triggered_at DESC, e.id DESC
             LIMIT ?2",
        )
        .map_err(|e| e.to_string())?;

    let iter = stmt
        .query_map(
            params![if only_unacked { 1i64 } else { 0i64 }, limit as i64],
            |r| {
                Ok(AlertItem {
                    id: r.get(0)?,
                    triggered_at: r.get(1)?,
                    rule_type: r.get(2)?,
                    app_name: r.get(3)?,
                    domain: r.get(4)?,
                    metric_val: r.get::<_, i64>(5)? as u64,
                    detail_json: r.get(6)?,
                    acked: r.get::<_, i64>(7)? != 0,
                })
            },
        )
        .map_err(|e| e.to_string())?;

    let mut out = Vec::new();
    for item in iter {
        out.push(item.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn ack_alert_sqlite(db_path: &str, alert_id: i64) -> Result<(), String> {
    let conn = Connection::open(db_path).map_err(|e| e.to_string())?;
    conn.execute(
        "UPDATE alert_events SET acked = 1 WHERE id = ?1",
        params![alert_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn ack_all_alerts_sqlite(db_path: &str) -> Result<(), String> {
    let conn = Connection::open(db_path).map_err(|e| e.to_string())?;
    conn.execute("UPDATE alert_events SET acked = 1 WHERE acked = 0", [])
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Seed a local demo SQLite database with realistic Proxy-node vs DIRECT split and sample alerts.
pub fn seed_demo_db(db_path: &str) -> Result<String, String> {
    let mut conn = Connection::open(db_path).map_err(|e| e.to_string())?;
    conn.execute_batch(SCHEMA_SQL).map_err(|e| e.to_string())?;
    for sql in [
        "ALTER TABLE traffic_1m ADD COLUMN proxy_bytes INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE traffic_1m ADD COLUMN direct_bytes INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE traffic_1h ADD COLUMN proxy_bytes INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE traffic_1h ADD COLUMN direct_bytes INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE traffic_1d ADD COLUMN proxy_bytes INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE traffic_1d ADD COLUMN direct_bytes INTEGER NOT NULL DEFAULT 0",
    ] {
        let _ = conn.execute(sql, []);
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1_760_000_000);
    let now_min = (now / 60) * 60;

    // (app, proc, domain, iface_kind, is_fake, rx, tx, is_proxy_node)
    let samples: &[(&str, &str, &str, i64, i64, i64, i64, bool)] = &[
        ("OneDrive.app", "OneDrive", "skydrive.wns.windows.com", 2, 1, 2_800_000, 120_000, true),
        ("Google Chrome.app", "Google Chrome Helper", "github.com", 1, 1, 950_000, 210_000, true),
        ("Google Chrome.app", "Google Chrome Helper", "www.googleapis.com", 1, 1, 420_000, 95_000, true),
        ("TencentDocs.app", "TencentDocs", "docs.qq.com", 1, 1, 580_000, 140_000, false),
        ("ChatGPT.app", "codex", "chatgpt.com", 2, 0, 310_000, 180_000, true),
        ("Gemini.app", "agy", "daily-cloudcode-pa.googleapis.com", 1, 1, 260_000, 90_000, true),
        ("node", "node", "registry.npmjs.org", 1, 1, 190_000, 45_000, false),
        ("WeChat.app", "WeChat", "2408:80f1:21:5000::13", 0, 0, 150_000, 85_000, false),
    ];

    let tx = conn.transaction().map_err(|e| e.to_string())?;
    for step in 0..30i64 {
        let ts = now_min - (29 - step) * 60;
        let wave = ((step % 6) + 1) as i64;
        let mut minute_rx = 0i64;
        let mut minute_tx = 0i64;

        for (app, proc_name, dom, iface_kind, is_fake, base_rx, base_tx, is_proxy) in samples {
            tx.execute(
                "INSERT INTO apps (app_name, updated_at) VALUES (?1, ?2)
                 ON CONFLICT(app_name) DO UPDATE SET updated_at = excluded.updated_at",
                params![app, ts],
            )
            .map_err(|e| e.to_string())?;
            let app_id: i64 = tx
                .query_row("SELECT id FROM apps WHERE app_name = ?1", params![app], |r| {
                    r.get(0)
                })
                .map_err(|e| e.to_string())?;

            let rx = (base_rx * wave) / 3;
            let tx_b = (base_tx * wave) / 3;
            let tot = rx + tx_b;
            let p_bytes = if *is_proxy { tot } else { 0 };
            let d_bytes = if *is_proxy { 0 } else { tot };
            minute_rx += rx;
            minute_tx += tx_b;

            tx.execute(
                "INSERT INTO traffic_1m
                    (ts_min, app_id, proc_name, domain, iface_kind, is_fake_ip, rx_bytes, tx_bytes, pkts, proxy_bytes, direct_bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(ts_min, app_id, proc_name, domain, iface_kind) DO UPDATE SET
                    rx_bytes = excluded.rx_bytes,
                    tx_bytes = excluded.tx_bytes,
                    pkts = excluded.pkts,
                    proxy_bytes = excluded.proxy_bytes,
                    direct_bytes = excluded.direct_bytes",
                params![ts, app_id, proc_name, dom, iface_kind, is_fake, rx, tx_b, 40 * wave, p_bytes, d_bytes],
            )
            .map_err(|e| e.to_string())?;
        }

        let wire_rx = (minute_rx as f64 * 1.05) as i64;
        let wire_tx = (minute_tx as f64 * 1.05) as i64;
        let proxy_fwd = (minute_rx + minute_tx) * 2;
        tx.execute(
            "INSERT INTO traffic_wire_1m (ts_min, phys_rx_bytes, phys_tx_bytes, proxy_fwd_bytes)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(ts_min) DO UPDATE SET
                phys_rx_bytes = excluded.phys_rx_bytes,
                phys_tx_bytes = excluded.phys_tx_bytes,
                proxy_fwd_bytes = excluded.proxy_fwd_bytes",
            params![ts, wire_rx, wire_tx, proxy_fwd],
        )
        .map_err(|e| e.to_string())?;
    }

    tx.execute(
        "INSERT INTO traffic_1h (ts_hour, app_id, domain, iface_kind, is_fake_ip, rx_bytes, tx_bytes, pkts, proxy_bytes, direct_bytes)
         SELECT (ts_min / 3600) * 3600, app_id, domain, iface_kind, MAX(is_fake_ip), SUM(rx_bytes), SUM(tx_bytes), SUM(pkts), SUM(proxy_bytes), SUM(direct_bytes)
         FROM traffic_1m GROUP BY 1, 2, 3, 4
         ON CONFLICT(ts_hour, app_id, domain, iface_kind) DO UPDATE SET
            rx_bytes = excluded.rx_bytes, tx_bytes = excluded.tx_bytes, pkts = excluded.pkts,
            proxy_bytes = excluded.proxy_bytes, direct_bytes = excluded.direct_bytes",
        [],
    )
    .map_err(|e| e.to_string())?;
    tx.execute(
        "INSERT INTO traffic_1d (ts_day, app_id, domain, iface_kind, is_fake_ip, rx_bytes, tx_bytes, pkts, proxy_bytes, direct_bytes)
         SELECT (ts_hour / 86400) * 86400, app_id, domain, iface_kind, MAX(is_fake_ip), SUM(rx_bytes), SUM(tx_bytes), SUM(pkts), SUM(proxy_bytes), SUM(direct_bytes)
         FROM traffic_1h GROUP BY 1, 2, 3, 4
         ON CONFLICT(ts_day, app_id, domain, iface_kind) DO UPDATE SET
            rx_bytes = excluded.rx_bytes, tx_bytes = excluded.tx_bytes, pkts = excluded.pkts,
            proxy_bytes = excluded.proxy_bytes, direct_bytes = excluded.direct_bytes",
        [],
    )
    .map_err(|e| e.to_string())?;

    tx.execute("DELETE FROM alert_events", [])
        .map_err(|e| e.to_string())?;
    let demo_alerts: &[(&str, &str, &str, i64, &str, i64)] = &[
        (
            "threshold",
            "OneDrive.app",
            "skydrive.wns.windows.com",
            68_500_000,
            "{\"scope\":\"app\",\"threshold\":52428800}",
            now_min - 120,
        ),
        (
            "spike",
            "Google Chrome.app",
            "github.com",
            14_200_000,
            "{\"baseline_per_min\":2100000,\"ratio\":6.8}",
            now_min - 360,
        ),
        (
            "idle_bg",
            "TencentDocs.app",
            "docs.qq.com",
            12_600_000,
            "{\"idle_secs\":1140,\"threshold\":10485760}",
            now_min - 780,
        ),
    ];
    for (rule, app, dom, metric, detail, ts) in demo_alerts {
        let app_id: Option<i64> = tx
            .query_row("SELECT id FROM apps WHERE app_name = ?1", params![app], |r| {
                r.get(0)
            })
            .ok();
        tx.execute(
            "INSERT INTO alert_events (triggered_at, rule_type, app_id, domain, metric_val, detail_json, acked)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
            params![ts, rule, app_id, dom, metric, detail],
        )
        .map_err(|e| e.to_string())?;
    }

    tx.commit().map_err(|e| e.to_string())?;
    Ok(db_path.to_string())
}
