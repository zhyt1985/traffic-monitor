-- Traffic Monitor SQLite Time-Series Schema (WAL Mode + 3-Tier Downsampling)
-- Tier 1: traffic_1m (minute-level detail, default retention 7 days)
-- Tier 2: traffic_1h (hour-level rollup,   default retention 90 days)
-- Tier 3: traffic_1d (day-level rollup,    default retention 365 days)

PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
PRAGMA auto_vacuum = INCREMENTAL;

-- 1. Application registry
CREATE TABLE IF NOT EXISTS apps (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    app_name    TEXT NOT NULL UNIQUE,
    bundle_id   TEXT NOT NULL DEFAULT '',
    exec_path   TEXT NOT NULL DEFAULT '',
    is_proxy    INTEGER NOT NULL DEFAULT 0,
    updated_at  INTEGER NOT NULL
);

-- 2. Minute-level App-View traffic (deduplicated business traffic)
CREATE TABLE IF NOT EXISTS traffic_1m (
    ts_min       INTEGER NOT NULL,       -- Unix timestamp aligned to 60s
    app_id       INTEGER NOT NULL,
    proc_name    TEXT NOT NULL,
    domain       TEXT NOT NULL,          -- Resolved domain, <local-proxy:...>, or fallback IP
    iface_kind   INTEGER NOT NULL,       -- 0:PHYS, 1:VPN, 2:LOOP, 3:OTHER
    is_fake_ip   INTEGER NOT NULL DEFAULT 0,
    rx_bytes     INTEGER NOT NULL DEFAULT 0,
    tx_bytes     INTEGER NOT NULL DEFAULT 0,
    pkts         INTEGER NOT NULL DEFAULT 0,
    proxy_bytes  INTEGER NOT NULL DEFAULT 0, -- Confirmed via VPN/Proxy node (consumes VPN quota)
    direct_bytes INTEGER NOT NULL DEFAULT 0, -- Confirmed DIRECT (does not consume VPN quota)
    PRIMARY KEY (ts_min, app_id, proc_name, domain, iface_kind)
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_t1m_ts_app    ON traffic_1m (ts_min, app_id);
CREATE INDEX IF NOT EXISTS idx_t1m_ts_domain ON traffic_1m (ts_min, domain);

-- 3. Minute-level Physical-Wire total (for ISP/bandwidth reconciliation & proxy overhead ratio)
CREATE TABLE IF NOT EXISTS traffic_wire_1m (
    ts_min          INTEGER PRIMARY KEY,
    phys_rx_bytes   INTEGER NOT NULL DEFAULT 0,
    phys_tx_bytes   INTEGER NOT NULL DEFAULT 0,
    proxy_fwd_bytes INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;

-- 4. Hour-level rollup (default retention 90 days)
CREATE TABLE IF NOT EXISTS traffic_1h (
    ts_hour      INTEGER NOT NULL,       -- Unix timestamp aligned to 3600s
    app_id       INTEGER NOT NULL,
    domain       TEXT NOT NULL,
    iface_kind   INTEGER NOT NULL,
    is_fake_ip   INTEGER NOT NULL DEFAULT 0,
    rx_bytes     INTEGER NOT NULL DEFAULT 0,
    tx_bytes     INTEGER NOT NULL DEFAULT 0,
    pkts         INTEGER NOT NULL DEFAULT 0,
    proxy_bytes  INTEGER NOT NULL DEFAULT 0,
    direct_bytes INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (ts_hour, app_id, domain, iface_kind)
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_t1h_ts_app    ON traffic_1h (ts_hour, app_id);
CREATE INDEX IF NOT EXISTS idx_t1h_ts_domain ON traffic_1h (ts_hour, domain);

-- 5. Day-level rollup (default retention 365 days)
CREATE TABLE IF NOT EXISTS traffic_1d (
    ts_day       INTEGER NOT NULL,       -- Unix timestamp aligned to 86400s
    app_id       INTEGER NOT NULL,
    domain       TEXT NOT NULL,
    iface_kind   INTEGER NOT NULL,
    is_fake_ip   INTEGER NOT NULL DEFAULT 0,
    rx_bytes     INTEGER NOT NULL DEFAULT 0,
    tx_bytes     INTEGER NOT NULL DEFAULT 0,
    pkts         INTEGER NOT NULL DEFAULT 0,
    proxy_bytes  INTEGER NOT NULL DEFAULT 0,
    direct_bytes INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (ts_day, app_id, domain, iface_kind)
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_t1d_ts_app    ON traffic_1d (ts_day, app_id);
CREATE INDEX IF NOT EXISTS idx_t1d_ts_domain ON traffic_1d (ts_day, domain);

-- 6. Anomaly alert history
CREATE TABLE IF NOT EXISTS alert_events (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    triggered_at INTEGER NOT NULL,
    rule_type    TEXT NOT NULL,         -- threshold | spike | idle_bg | new_proc
    app_id       INTEGER,
    domain       TEXT,
    metric_val   INTEGER NOT NULL,
    detail_json  TEXT NOT NULL DEFAULT '{}',
    acked        INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_alerts_ts ON alert_events (triggered_at);
