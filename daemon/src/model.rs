use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(i64)]
pub enum IfaceKind {
    Phys = 0,
    Vpn = 1,
    Loop = 2,
    Other = 3,
}

impl IfaceKind {
    pub fn from_ifname(ifname: &str) -> Self {
        if ifname.starts_with("lo") {
            Self::Loop
        } else if ifname.starts_with("utun")
            || ifname.starts_with("ipsec")
            || ifname.starts_with("ppp")
            || ifname.starts_with("tun")
            || ifname.starts_with("tap")
            || ifname.starts_with("wg")
            || ifname.starts_with("feth")
            || ifname.to_ascii_lowercase().contains("wintun")
            || ifname.to_ascii_lowercase().contains("wireguard")
        {
            Self::Vpn
        } else if ifname.starts_with("en")
            || ifname.starts_with("eth")
            || ifname.starts_with("wlan")
            || ifname.starts_with("bridge")
        {
            Self::Phys
        } else {
            Self::Other
        }
    }

    pub fn from_i64(v: i64) -> Self {
        match v {
            0 => Self::Phys,
            1 => Self::Vpn,
            2 => Self::Loop,
            _ => Self::Other,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Phys => "PHYS",
            Self::Vpn => "VPN/TUN",
            Self::Loop => "LOOP",
            Self::Other => "OTHER",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Direction {
    In,
    Out,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum L4Proto {
    Tcp,
    Udp,
    Icmp,
    Other(u8),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FiveTuple {
    pub src_ip: String,
    pub dst_ip: String,
    pub src_port: u16,
    pub dst_port: u16,
    pub proto: L4Proto,
}

impl FiveTuple {
    pub fn canonical_key(&self) -> (String, u16, String, u16, L4Proto) {
        if (self.src_ip.as_str(), self.src_port) <= (self.dst_ip.as_str(), self.dst_port) {
            (
                self.src_ip.clone(),
                self.src_port,
                self.dst_ip.clone(),
                self.dst_port,
                self.proto,
            )
        } else {
            (
                self.dst_ip.clone(),
                self.dst_port,
                self.src_ip.clone(),
                self.src_port,
                self.proto,
            )
        }
    }
}

#[derive(Debug, Clone)]
pub struct PacketEvent {
    pub ts_sec: i64,
    pub ifname: String,
    pub ifkind: IfaceKind,
    pub pid: i32,
    pub comm: String,
    pub epid: i32,
    pub ecomm: String,
    pub app_name: String,
    pub exec_path: String,
    pub direction: Direction,
    pub wire_len: u64,
    pub ip_payload: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinuteBucket {
    pub ts_min: i64,
    pub app_name: String,
    pub exec_path: String,
    pub proc_name: String,
    pub domain: String,
    pub iface_kind: IfaceKind,
    pub is_fake_ip: bool,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub pkts: u64,
    pub proxy_bytes: u64,
    pub direct_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WireMinuteBucket {
    pub ts_min: i64,
    pub phys_rx_bytes: u64,
    pub phys_tx_bytes: u64,
    pub proxy_fwd_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupBy {
    App,
    Domain,
    Detail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimeRangeQuery {
    pub start_ts: i64,
    pub end_ts: i64,
    pub group_by: GroupBy,
    pub app_filter: Option<String>,
    pub domain_filter: Option<String>,
    pub iface_kind: Option<IfaceKind>,
    pub only_fake_ip: bool,
    pub only_proxy_node: bool,
    pub limit: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireSummary {
    pub phys_rx_bytes: u64,
    pub phys_tx_bytes: u64,
    pub proxy_fwd_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryResponse {
    pub granularity: String,
    pub start_ts: i64,
    pub end_ts: i64,
    pub app_total_bytes: u64,
    pub wire_summary: WireSummary,
    pub rows: Vec<TrafficStatRow>,
    pub series: Vec<TimeSeriesPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertEvent {
    pub id: i64,
    pub triggered_at: i64,
    pub rule_type: String,
    pub app_name: String,
    pub domain: Option<String>,
    pub metric_val: u64,
    pub detail_json: String,
    pub acked: bool,
}
