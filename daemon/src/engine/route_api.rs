use serde::Deserialize;
use std::collections::HashMap;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteKind {
    Unknown,
    Direct,
    ProxyNode,
}

#[derive(Debug, Clone)]
pub struct RouteInfo {
    pub kind: RouteKind,
    pub host: String,
    pub node_name: String,
}

#[derive(Debug, Default, Clone)]
pub struct MihomoSnapshot {
    pub connected: bool,
    pub endpoint: String,
    pub by_src_port: HashMap<u16, RouteInfo>,
    pub by_dst_ip: HashMap<String, RouteInfo>,
    pub by_domain: HashMap<String, RouteKind>,
}

impl MihomoSnapshot {
    pub fn resolve(
        &self,
        src_port: u16,
        dst_port: u16,
        remote_ip: &str,
        known_domain: Option<&str>,
    ) -> (RouteKind, Option<String>) {
        if let Some(info) = self
            .by_src_port
            .get(&src_port)
            .or_else(|| self.by_src_port.get(&dst_port))
        {
            let host = if info.host.is_empty() {
                None
            } else {
                Some(info.host.clone())
            };
            return (info.kind, host);
        }
        if let Some(info) = self.by_dst_ip.get(remote_ip) {
            let host = if info.host.is_empty() {
                None
            } else {
                Some(info.host.clone())
            };
            return (info.kind, host);
        }
        if let Some(dom) = known_domain {
            if let Some(&kind) = self.by_domain.get(&dom.to_ascii_lowercase()) {
                return (kind, None);
            }
        }
        (RouteKind::Unknown, None)
    }
}

#[derive(Debug, Deserialize)]
struct ConnectionsResponse {
    #[serde(default)]
    connections: Option<Vec<ConnectionItem>>,
}

#[derive(Debug, Deserialize)]
struct ConnectionItem {
    #[serde(default)]
    metadata: ConnectionMetadata,
    #[serde(default)]
    chains: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct ConnectionMetadata {
    #[serde(rename = "sourcePort", default)]
    source_port: String,
    #[serde(rename = "destinationIP", default)]
    destination_ip: String,
    #[serde(default)]
    host: String,
}

#[derive(Debug, Clone, Default)]
pub struct MihomoConfig {
    pub api_url: Option<String>,
    pub secret: Option<String>,
}

pub struct MihomoClient {
    cfg: MihomoConfig,
    agent: ureq::Agent,
    detected_endpoint: Option<String>,
    domain_memory: HashMap<String, RouteKind>,
}

impl MihomoClient {
    pub fn new(cfg: MihomoConfig) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_millis(250))
            .timeout_read(Duration::from_millis(350))
            .build();
        Self {
            cfg,
            agent,
            detected_endpoint: None,
            domain_memory: HashMap::with_capacity(1024),
        }
    }

    pub fn poll_snapshot(&mut self) -> MihomoSnapshot {
        let candidates: Vec<String> = if let Some(ref explicit) = self.cfg.api_url {
            vec![explicit.clone()]
        } else if let Some(ref cached) = self.detected_endpoint {
            vec![cached.clone()]
        } else {
            let mut list = discover_unix_sockets();
            list.push("http://localhost:9097".to_string());
            list.push("http://localhost:9090".to_string());
            list
        };

        let secret = self.cfg.secret.as_deref().filter(|s| !s.is_empty());

        for ep in candidates {
            if let Some(body) = self.fetch_connections(&ep, secret) {
                self.detected_endpoint = Some(ep.clone());
                return self.parse_snapshot(&ep, &body);
            }
        }

        self.detected_endpoint = None;
        MihomoSnapshot {
            connected: false,
            endpoint: String::new(),
            by_src_port: HashMap::new(),
            by_dst_ip: HashMap::new(),
            by_domain: self.domain_memory.clone(),
        }
    }

    fn fetch_connections(&self, endpoint: &str, secret: Option<&str>) -> Option<String> {
        let trimmed = endpoint.trim();
        if let Some(sock_path) = trimmed
            .strip_prefix("unix://")
            .or_else(|| trimmed.starts_with('/').then_some(trimmed))
        {
            return fetch_via_unix_socket(sock_path, secret);
        }

        let base = trimmed.trim_end_matches('/');
        let url = match secret {
            Some(tok) => format!("{}/connections?token={}", base, tok),
            None => format!("{}/connections", base),
        };
        let resp = self.agent.get(&url).call().ok()?;
        resp.into_string().ok()
    }

    fn parse_snapshot(&mut self, endpoint: &str, json_body: &str) -> MihomoSnapshot {
        let mut snap = MihomoSnapshot {
            connected: true,
            endpoint: endpoint.to_string(),
            by_src_port: HashMap::new(),
            by_dst_ip: HashMap::new(),
            by_domain: self.domain_memory.clone(),
        };

        let Ok(parsed) = serde_json::from_str::<ConnectionsResponse>(json_body) else {
            return snap;
        };
        let Some(conns) = parsed.connections else {
            return snap;
        };

        for c in conns {
            let kind = classify_chains(&c.chains);
            if kind == RouteKind::Unknown {
                continue;
            }
            let host = c.metadata.host.trim().to_ascii_lowercase();
            let node_name = c.chains.first().cloned().unwrap_or_default();
            let info = RouteInfo {
                kind,
                host: host.clone(),
                node_name,
            };

            if let Ok(sp) = c.metadata.source_port.parse::<u16>() {
                if sp > 0 {
                    snap.by_src_port.insert(sp, info.clone());
                }
            }
            if !c.metadata.destination_ip.is_empty() {
                snap.by_dst_ip
                    .insert(c.metadata.destination_ip.clone(), info.clone());
            }
            if !host.is_empty() {
                if self.domain_memory.len() > 4096 {
                    self.domain_memory.clear();
                }
                self.domain_memory.insert(host.clone(), kind);
                snap.by_domain.insert(host, kind);
            }
        }

        snap
    }
}

#[cfg(unix)]
fn discover_unix_sockets() -> Vec<String> {
    let mut found = Vec::new();
    let users_dir = std::path::Path::new("/var/run/clash-verge-service/users");
    if let Ok(entries) = std::fs::read_dir(users_dir) {
        for entry in entries.flatten() {
            let sock = entry.path().join("verge-mihomo.sock");
            if sock.exists() {
                found.push(format!("unix://{}", sock.to_string_lossy()));
            }
        }
    }
    for fixed in [
        "/tmp/verge/verge-mihomo.sock",
        "/var/tmp/verge/verge-mihomo.sock",
        "/tmp/verge-mihomo.sock",
    ] {
        if std::path::Path::new(fixed).exists() {
            found.push(format!("unix://{}", fixed));
        }
    }
    found
}

#[cfg(not(unix))]
fn discover_unix_sockets() -> Vec<String> {
    Vec::new()
}

#[cfg(unix)]
fn fetch_via_unix_socket(sock_path: &str, secret: Option<&str>) -> Option<String> {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    let mut stream = UnixStream::connect(sock_path).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(350)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(250)));

    let path = match secret {
        Some(tok) => format!("/connections?token={}", tok),
        None => "/connections".to_string(),
    };
    let req = format!(
        "GET {} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        path
    );
    stream.write_all(req.as_bytes()).ok()?;

    let mut raw = Vec::with_capacity(8192);
    let _ = stream.read_to_end(&mut raw);
    parse_http_response_body(&raw)
}

#[cfg(not(unix))]
fn fetch_via_unix_socket(_sock_path: &str, _secret: Option<&str>) -> Option<String> {
    None
}

fn parse_http_response_body(raw: &[u8]) -> Option<String> {
    let sep = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let header_str = std::str::from_utf8(&raw[..sep]).ok()?;
    let status_line = header_str.lines().next()?;
    if !status_line.contains(" 200") {
        return None;
    }
    let body_bytes = &raw[sep + 4..];
    let is_chunked = header_str
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked");
    if is_chunked {
        decode_chunked_body(body_bytes)
    } else {
        std::str::from_utf8(body_bytes).ok().map(|s| s.to_string())
    }
}

fn decode_chunked_body(mut data: &[u8]) -> Option<String> {
    let mut out = Vec::with_capacity(data.len());
    loop {
        let crlf = data.windows(2).position(|w| w == b"\r\n")?;
        let size_str = std::str::from_utf8(&data[..crlf])
            .ok()?
            .split(';')
            .next()?
            .trim();
        let size = usize::from_str_radix(size_str, 16).ok()?;
        data = &data[crlf + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size {
            return None;
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    String::from_utf8(out).ok()
}

pub fn classify_chains(chains: &[String]) -> RouteKind {
    if chains.is_empty() {
        return RouteKind::Unknown;
    }
    for item in chains {
        let u = item.trim().to_ascii_uppercase();
        if u == "DIRECT" || u == "REJECT" || u == "REJECT-DROP" || u == "PASS" {
            return RouteKind::Direct;
        }
    }
    RouteKind::ProxyNode
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_route_chains_and_snapshot() {
        assert_eq!(
            classify_chains(&["JP-01".to_string(), "Proxy".to_string()]),
            RouteKind::ProxyNode
        );
        assert_eq!(classify_chains(&["DIRECT".to_string()]), RouteKind::Direct);

        let sample = r#"{
            "connections": [
                {
                    "metadata": { "sourcePort": "54321", "destinationIP": "198.18.0.42", "host": "api.example.com" },
                    "chains": ["JP-01", "Proxy"]
                },
                {
                    "metadata": { "sourcePort": "54322", "destinationIP": "198.18.0.14", "host": "direct.example.org" },
                    "chains": ["DIRECT"]
                }
            ]
        }"#;

        let mut client = MihomoClient::new(MihomoConfig::default());
        let snap = client.parse_snapshot("http://localhost:9097", sample);
        assert!(snap.connected);

        let (r1, h1) = snap.resolve(54321, 7897, "127.0.0.1", None);
        assert_eq!(r1, RouteKind::ProxyNode);
        assert_eq!(h1.as_deref(), Some("api.example.com"));

        let (r2, h2) = snap.resolve(54322, 443, "198.18.0.14", None);
        assert_eq!(r2, RouteKind::Direct);
        assert_eq!(h2.as_deref(), Some("direct.example.org"));
    }

    #[test]
    fn test_http_unix_response_parsers() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"connections\":[]}";
        assert_eq!(
            parse_http_response_body(plain).as_deref(),
            Some("{\"connections\":[]}")
        );

        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n12\r\n{\"connections\":[]}\r\n0\r\n\r\n";
        assert_eq!(
            parse_http_response_body(chunked).as_deref(),
            Some("{\"connections\":[]}")
        );
    }
}
