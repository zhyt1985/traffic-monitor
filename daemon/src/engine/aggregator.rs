use crate::engine::route_api::{MihomoSnapshot, RouteKind};
use crate::engine::parser::{
    extract_dns_mappings, extract_http_host, extract_socks5_host, extract_tls_sni, is_loopback_ip,
    parse_ip_packet,
};
use crate::model::{
    Direction, IfaceKind, L4Proto, MinuteBucket, PacketEvent, WireMinuteBucket,
};
use std::collections::{HashMap, HashSet};

const DEFAULT_PROXY_CORES: &[&str] = &[
    "verge-mihomo",
    "mihomo",
    "clash",
    "sing-box",
    "surge",
    "stash",
    "flclash",
];

#[derive(Debug, Clone)]
pub struct AggregatorConfig {
    pub dedup_proxy: bool,
    pub custom_proxy_procs: Vec<String>,
    pub local_proxy_ports: HashSet<u16>,
}

impl Default for AggregatorConfig {
    fn default() -> Self {
        Self {
            dedup_proxy: true,
            custom_proxy_procs: Vec::new(),
            local_proxy_ports: HashSet::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct BucketKey {
    ts_min: i64,
    app_name: String,
    proc_name: String,
    domain: String,
    iface_kind: IfaceKind,
}

#[derive(Debug, Default)]
struct BucketVal {
    exec_path: String,
    is_fake_ip: bool,
    rx_bytes: u64,
    tx_bytes: u64,
    pkts: u64,
    proxy_bytes: u64,
    direct_bytes: u64,
}

struct DnsCacheEntry {
    domain: String,
    is_fake_ip: bool,
}

pub struct TrafficAggregator {
    cfg: AggregatorConfig,
    dns_cache: HashMap<String, DnsCacheEntry>,
    flow_cache: HashMap<(String, u16, String, u16, L4Proto), String>,
    mihomo: MihomoSnapshot,
    buckets: HashMap<BucketKey, BucketVal>,
    wire_buckets: HashMap<i64, WireMinuteBucket>,
}

impl TrafficAggregator {
    pub fn new(cfg: AggregatorConfig) -> Self {
        Self {
            cfg,
            dns_cache: HashMap::with_capacity(2048),
            flow_cache: HashMap::with_capacity(4096),
            mihomo: MihomoSnapshot::default(),
            buckets: HashMap::with_capacity(1024),
            wire_buckets: HashMap::with_capacity(16),
        }
    }

    pub fn update_mihomo_snapshot(&mut self, snap: MihomoSnapshot) {
        self.mihomo = snap;
    }

    pub fn is_proxy_process(&self, app_name: &str, comm: &str) -> bool {
        let app_l = app_name.to_ascii_lowercase();
        let comm_l = comm.to_ascii_lowercase();
        if DEFAULT_PROXY_CORES
            .iter()
            .any(|p| app_l.contains(p) || comm_l.contains(p))
        {
            return true;
        }
        self.cfg.custom_proxy_procs.iter().any(|p| {
            let pl = p.to_ascii_lowercase();
            !pl.is_empty() && (app_l.contains(&pl) || comm_l.contains(&pl))
        })
    }

    fn put_dns(&mut self, ip: String, domain: String, is_fake_ip: bool) {
        if is_loopback_ip(&ip) || domain.is_empty() {
            return;
        }
        if self.dns_cache.len() > 8192 {
            self.dns_cache.clear();
        }
        self.dns_cache
            .insert(ip, DnsCacheEntry { domain, is_fake_ip });
    }

    fn put_flow(&mut self, key: (String, u16, String, u16, L4Proto), domain: String) {
        if self.flow_cache.len() > 16384 {
            self.flow_cache.clear();
        }
        self.flow_cache.insert(key, domain);
    }

    pub fn ingest(&mut self, ev: &PacketEvent) {
        let Some(pkt) = parse_ip_packet(&ev.ip_payload) else {
            return;
        };
        let ts_min = (ev.ts_sec / 60) * 60;

        // 1. Physical-Wire totals
        if ev.ifkind == IfaceKind::Phys {
            let w = self.wire_buckets.entry(ts_min).or_insert_with(|| WireMinuteBucket {
                ts_min,
                ..Default::default()
            });
            match ev.direction {
                Direction::In => w.phys_rx_bytes += ev.wire_len,
                Direction::Out => w.phys_tx_bytes += ev.wire_len,
            }
        }

        // 2. DNS responses
        if pkt.tuple.proto == L4Proto::Udp
            && (pkt.tuple.src_port == 53 || pkt.tuple.dst_port == 53)
            && pkt.payload.len() >= 12
        {
            for m in extract_dns_mappings(pkt.payload) {
                self.put_dns(m.ip, m.domain, m.is_fake_ip);
            }
        }

        // 3. TLS SNI / HTTP / SOCKS5
        let flow_key = pkt.tuple.canonical_key();
        if pkt.tuple.proto == L4Proto::Tcp && !pkt.payload.is_empty() {
            if let Some(sni) = extract_tls_sni(pkt.payload) {
                self.put_flow(flow_key.clone(), sni.clone());
                if ev.direction == Direction::Out && !is_loopback_ip(&pkt.tuple.dst_ip) {
                    self.put_dns(pkt.tuple.dst_ip.clone(), sni, pkt.is_fake_ip_dst);
                }
            } else if let Some((host, is_conn)) = extract_http_host(pkt.payload) {
                self.put_flow(flow_key.clone(), host.clone());
                if ev.direction == Direction::Out && !is_conn && !is_loopback_ip(&pkt.tuple.dst_ip) {
                    self.put_dns(pkt.tuple.dst_ip.clone(), host, pkt.is_fake_ip_dst);
                }
            } else if let Some(s5_host) = extract_socks5_host(pkt.payload) {
                self.put_flow(flow_key.clone(), s5_host);
            }
        }

        // 4. Proxy deduplication
        let eff_comm = if ev.epid > 0 && !ev.ecomm.is_empty() {
            ev.ecomm.as_str()
        } else {
            ev.comm.as_str()
        };
        if self.cfg.dedup_proxy && self.is_proxy_process(&ev.app_name, eff_comm) {
            let w = self.wire_buckets.entry(ts_min).or_insert_with(|| WireMinuteBucket {
                ts_min,
                ..Default::default()
            });
            w.proxy_fwd_bytes += ev.wire_len;
            return;
        }

        // 5. Optional local IPC filter on loopback
        if ev.ifkind == IfaceKind::Loop && !self.cfg.local_proxy_ports.is_empty() {
            let touches_proxy_port = self.cfg.local_proxy_ports.contains(&pkt.tuple.src_port)
                || self.cfg.local_proxy_ports.contains(&pkt.tuple.dst_port);
            if !touches_proxy_port {
                return;
            }
        }

        // 6. Domain resolution + Mihomo routing classification (ProxyNode vs Direct)
        let (remote_ip, mut is_fake) = match ev.direction {
            Direction::Out => (pkt.tuple.dst_ip.as_str(), pkt.is_fake_ip_dst),
            Direction::In => (pkt.tuple.src_ip.as_str(), pkt.is_fake_ip_src),
        };

        let mut resolved_domain: Option<String> = self.flow_cache.get(&flow_key).cloned();
        if resolved_domain.is_none() && !is_loopback_ip(remote_ip) {
            if let Some(d) = self.dns_cache.get(remote_ip) {
                if d.is_fake_ip {
                    is_fake = true;
                }
                resolved_domain = Some(d.domain.clone());
            }
        }

        let route_kind = if ev.ifkind == IfaceKind::Phys {
            RouteKind::Direct
        } else {
            let (rk, mihomo_host) = self.mihomo.resolve(
                pkt.tuple.src_port,
                pkt.tuple.dst_port,
                remote_ip,
                resolved_domain.as_deref(),
            );
            // Enrich missing domain (e.g. pre-existing lo0 / Fake-IP flows) from Mihomo metadata!
            if resolved_domain.is_none() {
                if let Some(h) = mihomo_host {
                    self.put_flow(flow_key.clone(), h.clone());
                    resolved_domain = Some(h);
                }
            }
            rk
        };

        let domain = match resolved_domain {
            Some(d) if !d.is_empty() => d,
            _ if is_loopback_ip(remote_ip) => format!("<local-proxy:{}>", remote_ip),
            _ => remote_ip.to_string(),
        };

        // 7. Accumulate into 1-minute bucket
        let key = BucketKey {
            ts_min,
            app_name: ev.app_name.clone(),
            proc_name: if eff_comm.is_empty() {
                ev.app_name.clone()
            } else {
                eff_comm.to_string()
            },
            domain,
            iface_kind: ev.ifkind,
        };
        let entry = self.buckets.entry(key).or_default();
        if entry.exec_path.is_empty() && !ev.exec_path.is_empty() {
            entry.exec_path = ev.exec_path.clone();
        }
        if is_fake {
            entry.is_fake_ip = true;
        }
        match ev.direction {
            Direction::In => entry.rx_bytes += ev.wire_len,
            Direction::Out => entry.tx_bytes += ev.wire_len,
        }
        match route_kind {
            RouteKind::ProxyNode => entry.proxy_bytes += ev.wire_len,
            RouteKind::Direct => entry.direct_bytes += ev.wire_len,
            RouteKind::Unknown => {}
        }
        entry.pkts += 1;
    }

    pub fn drain_buckets(&mut self) -> (Vec<MinuteBucket>, Vec<WireMinuteBucket>) {
        let app_buckets: Vec<MinuteBucket> = self
            .buckets
            .drain()
            .map(|(k, v)| MinuteBucket {
                ts_min: k.ts_min,
                app_name: k.app_name,
                exec_path: v.exec_path,
                proc_name: k.proc_name,
                domain: k.domain,
                iface_kind: k.iface_kind,
                is_fake_ip: v.is_fake_ip,
                rx_bytes: v.rx_bytes,
                tx_bytes: v.tx_bytes,
                pkts: v.pkts,
                proxy_bytes: v.proxy_bytes,
                direct_bytes: v.direct_bytes,
            })
            .collect();

        let wire_buckets: Vec<WireMinuteBucket> = self.wire_buckets.drain().map(|(_, v)| v).collect();
        (app_buckets, wire_buckets)
    }
}
