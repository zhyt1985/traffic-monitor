use crate::model::{
    AlertEvent, GroupBy, IfaceKind, MinuteBucket, QueryResponse, TimeRangeQuery, TimeSeriesPoint,
    TrafficStatRow, WireMinuteBucket, WireSummary,
};
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::path::Path;

const SCHEMA_SQL: &str = include_str!("../../sql/schema.sql");

pub const RETENTION_1M_SECS: i64 = 7 * 86_400;
pub const RETENTION_1H_SECS: i64 = 90 * 86_400;
pub const RETENTION_1D_SECS: i64 = 365 * 86_400;

const ROUTE_1M_MAX_SPAN: i64 = 48 * 3_600;
const ROUTE_1H_MAX_SPAN: i64 = 30 * 86_400;

pub struct SqliteStore {
    conn: Connection,
}

impl SqliteStore {
    pub fn open<P: AsRef<Path>>(path: P) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA_SQL)?;
        Self::ensure_migrations(&conn);
        Ok(Self { conn })
    }

    pub fn open_in_memory() -> rusqlite::Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA_SQL)?;
        Self::ensure_migrations(&conn);
        Ok(Self { conn })
    }

    /// Backward-compatible migration for existing databases created before proxy_bytes/direct_bytes.
    fn ensure_migrations(conn: &Connection) {
        let stmts = [
            "ALTER TABLE traffic_1m ADD COLUMN proxy_bytes INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE traffic_1m ADD COLUMN direct_bytes INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE traffic_1h ADD COLUMN proxy_bytes INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE traffic_1h ADD COLUMN direct_bytes INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE traffic_1d ADD COLUMN proxy_bytes INTEGER NOT NULL DEFAULT 0",
            "ALTER TABLE traffic_1d ADD COLUMN direct_bytes INTEGER NOT NULL DEFAULT 0",
        ];
        for sql in stmts {
            let _ = conn.execute(sql, []);
        }
    }

    pub fn flush_buckets(
        &mut self,
        app_buckets: &[MinuteBucket],
        wire_buckets: &[WireMinuteBucket],
    ) -> rusqlite::Result<()> {
        if app_buckets.is_empty() && wire_buckets.is_empty() {
            return Ok(());
        }

        let tx = self.conn.transaction()?;
        {
            let mut upsert_app = tx.prepare_cached(
                "INSERT INTO apps (app_name, exec_path, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(app_name) DO UPDATE SET
                   exec_path = CASE WHEN excluded.exec_path != '' THEN excluded.exec_path ELSE apps.exec_path END,
                   updated_at = excluded.updated_at",
            )?;
            let mut get_app_id =
                tx.prepare_cached("SELECT id FROM apps WHERE app_name = ?1")?;

            let mut upsert_1m = tx.prepare_cached(
                "INSERT INTO traffic_1m
                    (ts_min, app_id, proc_name, domain, iface_kind, is_fake_ip, rx_bytes, tx_bytes, pkts, proxy_bytes, direct_bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(ts_min, app_id, proc_name, domain, iface_kind) DO UPDATE SET
                    is_fake_ip   = MAX(traffic_1m.is_fake_ip, excluded.is_fake_ip),
                    rx_bytes     = traffic_1m.rx_bytes + excluded.rx_bytes,
                    tx_bytes     = traffic_1m.tx_bytes + excluded.tx_bytes,
                    pkts         = traffic_1m.pkts + excluded.pkts,
                    proxy_bytes  = traffic_1m.proxy_bytes + excluded.proxy_bytes,
                    direct_bytes = traffic_1m.direct_bytes + excluded.direct_bytes",
            )?;

            for b in app_buckets {
                upsert_app.execute(params![b.app_name, b.exec_path, b.ts_min])?;
                let app_id: i64 = get_app_id.query_row(params![b.app_name], |r| r.get(0))?;
                upsert_1m.execute(params![
                    b.ts_min,
                    app_id,
                    b.proc_name,
                    b.domain,
                    b.iface_kind as i64,
                    if b.is_fake_ip { 1i64 } else { 0i64 },
                    b.rx_bytes as i64,
                    b.tx_bytes as i64,
                    b.pkts as i64,
                    b.proxy_bytes as i64,
                    b.direct_bytes as i64
                ])?;
            }

            let mut upsert_wire = tx.prepare_cached(
                "INSERT INTO traffic_wire_1m (ts_min, phys_rx_bytes, phys_tx_bytes, proxy_fwd_bytes)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(ts_min) DO UPDATE SET
                    phys_rx_bytes   = traffic_wire_1m.phys_rx_bytes + excluded.phys_rx_bytes,
                    phys_tx_bytes   = traffic_wire_1m.phys_tx_bytes + excluded.phys_tx_bytes,
                    proxy_fwd_bytes = traffic_wire_1m.proxy_fwd_bytes + excluded.proxy_fwd_bytes",
            )?;
            for w in wire_buckets {
                upsert_wire.execute(params![
                    w.ts_min,
                    w.phys_rx_bytes as i64,
                    w.phys_tx_bytes as i64,
                    w.proxy_fwd_bytes as i64
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn run_rollup_and_retention(&mut self, now_ts: i64) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;

        tx.execute(
            "INSERT INTO traffic_1h (ts_hour, app_id, domain, iface_kind, is_fake_ip, rx_bytes, tx_bytes, pkts, proxy_bytes, direct_bytes)
             SELECT
                 (ts_min / 3600) * 3600 AS ts_hour,
                 app_id,
                 domain,
                 iface_kind,
                 MAX(is_fake_ip),
                 SUM(rx_bytes),
                 SUM(tx_bytes),
                 SUM(pkts),
                 SUM(proxy_bytes),
                 SUM(direct_bytes)
             FROM traffic_1m
             GROUP BY ts_hour, app_id, domain, iface_kind
             ON CONFLICT(ts_hour, app_id, domain, iface_kind) DO UPDATE SET
                 is_fake_ip   = MAX(traffic_1h.is_fake_ip, excluded.is_fake_ip),
                 rx_bytes     = excluded.rx_bytes,
                 tx_bytes     = excluded.tx_bytes,
                 pkts         = excluded.pkts,
                 proxy_bytes  = excluded.proxy_bytes,
                 direct_bytes = excluded.direct_bytes",
            [],
        )?;

        tx.execute(
            "INSERT INTO traffic_1d (ts_day, app_id, domain, iface_kind, is_fake_ip, rx_bytes, tx_bytes, pkts, proxy_bytes, direct_bytes)
             SELECT
                 (ts_hour / 86400) * 86400 AS ts_day,
                 app_id,
                 domain,
                 iface_kind,
                 MAX(is_fake_ip),
                 SUM(rx_bytes),
                 SUM(tx_bytes),
                 SUM(pkts),
                 SUM(proxy_bytes),
                 SUM(direct_bytes)
             FROM traffic_1h
             GROUP BY ts_day, app_id, domain, iface_kind
             ON CONFLICT(ts_day, app_id, domain, iface_kind) DO UPDATE SET
                 is_fake_ip   = MAX(traffic_1d.is_fake_ip, excluded.is_fake_ip),
                 rx_bytes     = excluded.rx_bytes,
                 tx_bytes     = excluded.tx_bytes,
                 pkts         = excluded.pkts,
                 proxy_bytes  = excluded.proxy_bytes,
                 direct_bytes = excluded.direct_bytes",
            [],
        )?;

        tx.execute(
            "DELETE FROM traffic_1m WHERE ts_min < ?1",
            params![now_ts - RETENTION_1M_SECS],
        )?;
        tx.execute(
            "DELETE FROM traffic_wire_1m WHERE ts_min < ?1",
            params![now_ts - RETENTION_1M_SECS],
        )?;
        tx.execute(
            "DELETE FROM traffic_1h WHERE ts_hour < ?1",
            params![now_ts - RETENTION_1H_SECS],
        )?;
        tx.execute(
            "DELETE FROM traffic_1d WHERE ts_day < ?1",
            params![now_ts - RETENTION_1D_SECS],
        )?;

        tx.commit()?;
        let _ = self.conn.execute_batch("PRAGMA incremental_vacuum(200);");
        Ok(())
    }

    pub fn query_traffic(&self, req: &TimeRangeQuery) -> rusqlite::Result<QueryResponse> {
        let span = (req.end_ts - req.start_ts).max(0);
        let (table, ts_col, has_proc, granularity) = if span <= ROUTE_1M_MAX_SPAN {
            ("traffic_1m", "ts_min", true, "1m")
        } else if span <= ROUTE_1H_MAX_SPAN {
            ("traffic_1h", "ts_hour", false, "1h")
        } else {
            ("traffic_1d", "ts_day", false, "1d")
        };

        let (select_cols, group_cols) = match req.group_by {
            GroupBy::App => ("a.app_name, '*' AS proc_name, '*' AS domain", "a.app_name"),
            GroupBy::Domain => ("'*' AS app_name, '*' AS proc_name, t.domain", "t.domain"),
            GroupBy::Detail => {
                if has_proc {
                    (
                        "a.app_name, t.proc_name, t.domain",
                        "a.app_name, t.proc_name, t.domain",
                    )
                } else {
                    ("a.app_name, '*' AS proc_name, t.domain", "a.app_name, t.domain")
                }
            }
        };

        let app_like = req
            .app_filter
            .as_ref()
            .map(|s| format!("%{}%", s))
            .unwrap_or_default();
        let dom_like = req
            .domain_filter
            .as_ref()
            .map(|s| format!("%{}%", s))
            .unwrap_or_default();
        let iface_opt: i64 = req.iface_kind.map(|k| k as i64).unwrap_or(-1);
        let fake_opt: i64 = if req.only_fake_ip { 1 } else { 0 };
        let proxy_opt: i64 = if req.only_proxy_node { 1 } else { 0 };
        let limit = if req.limit == 0 { 50 } else { req.limit } as i64;
        let order_col = if req.only_proxy_node {
            "proxy_bytes"
        } else {
            "total_bytes"
        };

        let sql = format!(
            "SELECT
                {select_cols},
                MAX(t.is_fake_ip) AS is_fake_ip,
                SUM(CASE WHEN t.iface_kind = 0 THEN t.rx_bytes + t.tx_bytes ELSE 0 END) AS phys_bytes,
                SUM(CASE WHEN t.iface_kind = 1 THEN t.rx_bytes + t.tx_bytes ELSE 0 END) AS vpn_bytes,
                SUM(CASE WHEN t.iface_kind = 2 THEN t.rx_bytes + t.tx_bytes ELSE 0 END) AS loop_bytes,
                SUM(t.proxy_bytes) AS proxy_bytes,
                SUM(t.direct_bytes) AS direct_bytes,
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
               AND (?7 = 0 OR t.proxy_bytes > 0)
             GROUP BY {group_cols}
             ORDER BY {order_col} DESC
             LIMIT ?8"
        );

        let mut stmt = self.conn.prepare(&sql)?;
        let rows_iter = stmt.query_map(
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
        )?;

        let mut rows = Vec::new();
        let mut app_total_bytes = 0u64;
        for row in rows_iter {
            let r = row?;
            app_total_bytes += r.total_bytes;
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
                SUM(t.proxy_bytes) AS proxy_bytes,
                SUM(t.direct_bytes) AS direct_bytes
             FROM {table} t
             JOIN apps a ON a.id = t.app_id
             WHERE t.{ts_col} >= ?1 AND t.{ts_col} <= ?2
               AND (?3 = '' OR a.app_name LIKE ?3)
               AND (?4 = '' OR t.domain LIKE ?4)
               AND (?5 = -1 OR t.iface_kind = ?5)
               AND (?6 = 0 OR t.is_fake_ip = 1)
               AND (?7 = 0 OR t.proxy_bytes > 0)
             GROUP BY t.{ts_col}
             ORDER BY t.{ts_col} ASC"
        );

        let mut s_stmt = self.conn.prepare(&series_sql)?;
        let series_iter = s_stmt.query_map(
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
        )?;
        let mut series = Vec::new();
        for p in series_iter {
            series.push(p?);
        }

        let wire_summary = self.conn.query_row(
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
        )?;

        Ok(QueryResponse {
            granularity: granularity.to_string(),
            start_ts: req.start_ts,
            end_ts: req.end_ts,
            app_total_bytes,
            wire_summary,
            rows,
            series,
        })
    }

    pub fn insert_alert_events(&mut self, alerts: &[AlertEvent]) -> rusqlite::Result<()> {
        if alerts.is_empty() {
            return Ok(());
        }
        let tx = self.conn.transaction()?;
        {
            let mut get_app_id =
                tx.prepare_cached("SELECT id FROM apps WHERE app_name = ?1")?;
            let mut ins = tx.prepare_cached(
                "INSERT INTO alert_events (triggered_at, rule_type, app_id, domain, metric_val, detail_json, acked)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
            )?;
            for a in alerts {
                let app_id: Option<i64> = get_app_id
                    .query_row(params![a.app_name], |r| r.get(0))
                    .ok();
                ins.execute(params![
                    a.triggered_at,
                    a.rule_type,
                    app_id,
                    a.domain,
                    a.metric_val as i64,
                    a.detail_json
                ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_app_baselines(&self, now_ts: i64) -> rusqlite::Result<HashMap<String, f64>> {
        let since = now_ts - 7 * 86_400;
        let mut map = HashMap::new();
        let mut stmt = self.conn.prepare(
            "SELECT a.app_name, AVG(per_hour) / 60.0
             FROM (
                 SELECT app_id, ts_hour, SUM(rx_bytes + tx_bytes) AS per_hour
                 FROM traffic_1h
                 WHERE ts_hour >= ?1
                 GROUP BY app_id, ts_hour
             ) h
             JOIN apps a ON a.id = h.app_id
             GROUP BY a.app_name",
        )?;
        let rows = stmt.query_map(params![since], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
        })?;
        for row in rows {
            let (app, avg) = row?;
            if avg > 0.0 {
                map.insert(app, avg);
            }
        }
        Ok(map)
    }

    pub fn list_alerts(&self, only_unacked: bool, limit: usize) -> rusqlite::Result<Vec<AlertEvent>> {
        let mut stmt = self.conn.prepare(
            "SELECT e.id, e.triggered_at, e.rule_type, COALESCE(a.app_name, '<host>'),
                    e.domain, e.metric_val, e.detail_json, e.acked
             FROM alert_events e
             LEFT JOIN apps a ON a.id = e.app_id
             WHERE (?1 = 0 OR e.acked = 0)
             ORDER BY e.triggered_at DESC, e.id DESC
             LIMIT ?2",
        )?;
        let iter = stmt.query_map(
            params![if only_unacked { 1i64 } else { 0i64 }, limit as i64],
            |r| {
                Ok(AlertEvent {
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
        )?;
        let mut out = Vec::new();
        for item in iter {
            out.push(item?);
        }
        Ok(out)
    }

    #[allow(dead_code)]
    pub fn ack_alert(&mut self, alert_id: i64) -> rusqlite::Result<usize> {
        self.conn.execute(
            "UPDATE alert_events SET acked = 1 WHERE id = ?1",
            params![alert_id],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_proxy_bytes_rollup_and_filter() {
        let mut store = SqliteStore::open_in_memory().unwrap();
        let base_ts = 1_760_000_040i64;
        let buckets = vec![
            MinuteBucket {
                ts_min: base_ts,
                app_name: "OneDrive.app".to_string(),
                exec_path: String::new(),
                proc_name: "OneDrive".to_string(),
                domain: "api.example.com".to_string(),
                iface_kind: IfaceKind::Loop,
                is_fake_ip: false,
                rx_bytes: 50_000,
                tx_bytes: 1_000,
                pkts: 40,
                proxy_bytes: 51_000,
                direct_bytes: 0,
            },
            MinuteBucket {
                ts_min: base_ts,
                app_name: "TencentDocs.app".to_string(),
                exec_path: String::new(),
                proc_name: "TencentDocs".to_string(),
                domain: "direct.example.org".to_string(),
                iface_kind: IfaceKind::Vpn,
                is_fake_ip: true,
                rx_bytes: 20_000,
                tx_bytes: 5_000,
                pkts: 30,
                proxy_bytes: 0,
                direct_bytes: 25_000,
            },
        ];
        store.flush_buckets(&buckets, &[]).unwrap();
        store.run_rollup_and_retention(base_ts + 120).unwrap();

        let resp = store
            .query_traffic(&TimeRangeQuery {
                start_ts: base_ts - 60,
                end_ts: base_ts + 300,
                group_by: GroupBy::App,
                app_filter: None,
                domain_filter: None,
                iface_kind: None,
                only_fake_ip: false,
                only_proxy_node: true,
                limit: 10,
            })
            .unwrap();
        assert_eq!(resp.rows.len(), 1);
        assert_eq!(resp.rows[0].app_name, "OneDrive.app");
        assert_eq!(resp.rows[0].proxy_bytes, 51_000);
    }
}
