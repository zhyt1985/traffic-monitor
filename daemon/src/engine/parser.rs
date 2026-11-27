use crate::model::{FiveTuple, L4Proto};
use std::net::{Ipv4Addr, Ipv6Addr};

#[derive(Debug, Clone)]
pub struct ParsedIpPacket<'a> {
    pub tuple: FiveTuple,
    pub payload: &'a [u8],
    pub is_fake_ip_src: bool,
    pub is_fake_ip_dst: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsMapping {
    pub ip: String,
    pub domain: String,
    pub is_fake_ip: bool,
}

/// Returns true if IPv4 falls inside 198.18.0.0/15 (RFC 2544 / Clash & Surge Fake-IP pool).
pub fn is_fake_ipv4(ip: Ipv4Addr) -> bool {
    (u32::from(ip) & 0xFFFE_0000) == 0xC612_0000
}

/// Guard against polluting the global IP->Domain cache with loopback or unspecified addresses.
pub fn is_loopback_ip(ip: &str) -> bool {
    ip.starts_with("127.")
        || ip == "::1"
        || ip.to_ascii_lowercase().starts_with("::ffff:127.")
        || ip == "0.0.0.0"
        || ip == "::"
}

pub fn parse_ip_packet(data: &[u8]) -> Option<ParsedIpPacket<'_>> {
    if data.len() < 20 {
        return None;
    }
    let ver = data[0] >> 4;
    let (src_ip, dst_ip, is_fake_src, is_fake_dst, next_proto, l4): (
        String,
        String,
        bool,
        bool,
        u8,
        &[u8],
    ) = match ver {
        4 => {
            let ihl = ((data[0] & 0x0F) as usize) * 4;
            if ihl < 20 || ihl > data.len() {
                return None;
            }
            let tot_len = u16::from_be_bytes([data[2], data[3]]) as usize;
            let eff_len = if tot_len >= ihl && tot_len < data.len() {
                tot_len
            } else {
                data.len()
            };
            let src = Ipv4Addr::new(data[12], data[13], data[14], data[15]);
            let dst = Ipv4Addr::new(data[16], data[17], data[18], data[19]);
            (
                src.to_string(),
                dst.to_string(),
                is_fake_ipv4(src),
                is_fake_ipv4(dst),
                data[9],
                &data[ihl..eff_len],
            )
        }
        6 => {
            if data.len() < 40 {
                return None;
            }
            let plen = u16::from_be_bytes([data[4], data[5]]) as usize;
            let eff_len = if plen > 0 && plen + 40 < data.len() {
                plen + 40
            } else {
                data.len()
            };
            let src_arr: [u8; 16] = data[8..24].try_into().ok()?;
            let dst_arr: [u8; 16] = data[24..40].try_into().ok()?;
            let src = Ipv6Addr::from(src_arr);
            let dst = Ipv6Addr::from(dst_arr);

            let mut next_hdr = data[6];
            let mut off = 40usize;
            for _ in 0..6 {
                match next_hdr {
                    0 | 43 | 60 => {
                        if off + 2 > eff_len {
                            break;
                        }
                        let nh = data[off];
                        let ext_len = ((data[off + 1] as usize) + 1) * 8;
                        if off + ext_len > eff_len {
                            break;
                        }
                        off += ext_len;
                        next_hdr = nh;
                    }
                    44 => {
                        if off + 8 > eff_len {
                            break;
                        }
                        next_hdr = data[off];
                        off += 8;
                    }
                    _ => break,
                }
            }
            (
                src.to_string(),
                dst.to_string(),
                false,
                false,
                next_hdr,
                &data[off..eff_len],
            )
        }
        _ => return None,
    };

    let (proto, src_port, dst_port, payload) = match next_proto {
        6 => {
            if l4.len() >= 20 {
                let sp = u16::from_be_bytes([l4[0], l4[1]]);
                let dp = u16::from_be_bytes([l4[2], l4[3]]);
                let doff = (((l4[12] >> 4) & 0x0F) as usize) * 4;
                let pl = if doff >= 20 && doff <= l4.len() {
                    &l4[doff..]
                } else {
                    &[]
                };
                (L4Proto::Tcp, sp, dp, pl)
            } else {
                (L4Proto::Tcp, 0, 0, &[][..])
            }
        }
        17 => {
            if l4.len() >= 8 {
                let sp = u16::from_be_bytes([l4[0], l4[1]]);
                let dp = u16::from_be_bytes([l4[2], l4[3]]);
                (L4Proto::Udp, sp, dp, &l4[8..])
            } else {
                (L4Proto::Udp, 0, 0, &[][..])
            }
        }
        1 | 58 => (L4Proto::Icmp, 0, 0, &[][..]),
        other => (L4Proto::Other(other), 0, 0, &[][..]),
    };

    Some(ParsedIpPacket {
        tuple: FiveTuple {
            src_ip,
            dst_ip,
            src_port,
            dst_port,
            proto,
        },
        payload,
        is_fake_ip_src: is_fake_src,
        is_fake_ip_dst: is_fake_dst,
    })
}

fn is_valid_host_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_')
}

/// Extract SNI hostname from a TLS ClientHello record.
pub fn extract_tls_sni(payload: &[u8]) -> Option<String> {
    if payload.len() < 43 || payload[0] != 0x16 || payload[1] != 0x03 || payload[5] != 0x01 {
        return None;
    }
    let mut pos = 9 + 2 + 32; // record(5) + handshake(4) + version(2) + random(32)
    if pos >= payload.len() {
        return None;
    }

    let sid_len = payload[pos] as usize;
    pos += 1 + sid_len;
    if pos + 2 > payload.len() {
        return None;
    }

    let cs_len = u16::from_be_bytes([payload[pos], payload[pos + 1]]) as usize;
    pos += 2 + cs_len;
    if pos >= payload.len() {
        return None;
    }

    let comp_len = payload[pos] as usize;
    pos += 1 + comp_len;
    if pos + 2 > payload.len() {
        return None;
    }

    let ext_total = u16::from_be_bytes([payload[pos], payload[pos + 1]]) as usize;
    pos += 2;
    let ext_end = (pos + ext_total).min(payload.len());

    while pos + 4 <= ext_end {
        let ext_type = u16::from_be_bytes([payload[pos], payload[pos + 1]]);
        let ext_len = u16::from_be_bytes([payload[pos + 2], payload[pos + 3]]) as usize;
        pos += 4;
        if pos + ext_len > ext_end {
            break;
        }
        if ext_type == 0x0000 && ext_len >= 5 {
            let mut spos = pos + 2;
            let send = pos + ext_len;
            while spos + 3 <= send {
                let name_type = payload[spos];
                let name_len = u16::from_be_bytes([payload[spos + 1], payload[spos + 2]]) as usize;
                spos += 3;
                if spos + name_len > send {
                    break;
                }
                if name_type == 0 && name_len > 0 && name_len < 256 {
                    let raw = &payload[spos..spos + name_len];
                    if raw.iter().all(|&b| is_valid_host_byte(b)) {
                        return Some(String::from_utf8_lossy(raw).to_ascii_lowercase());
                    }
                }
                spos += name_len;
            }
        }
        pos += ext_len;
    }
    None
}

/// Extract HTTP Host header or HTTP proxy CONNECT target domain.
/// Returns `Some((domain, is_connect_proxy))`.
pub fn extract_http_host(payload: &[u8]) -> Option<(String, bool)> {
    if payload.len() < 12 {
        return None;
    }
    let text = std::str::from_utf8(&payload[..payload.len().min(2048)]).ok()?;
    if let Some(rest) = text.strip_prefix("CONNECT ") {
        let token = rest.split_whitespace().next()?;
        let host = sanitize_host(token)?;
        return Some((host, true));
    }

    let is_http = ["GET ", "POST ", "PUT ", "HEAD ", "DELETE ", "OPTIONS ", "PATCH "]
        .iter()
        .any(|m| text.starts_with(m));
    if !is_http {
        return None;
    }

    for line in text.lines().skip(1) {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("host") {
                return sanitize_host(v).map(|h| (h, false));
            }
        }
    }
    None
}

fn sanitize_host(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let host_only = if trimmed.starts_with('[') {
        trimmed
    } else {
        trimmed.split(':').next().unwrap_or(trimmed)
    };
    if host_only.is_empty() || host_only.len() >= 256 {
        return None;
    }
    if host_only
        .bytes()
        .all(|b| is_valid_host_byte(b) || matches!(b, b'[' | b']' | b':'))
    {
        Some(host_only.to_ascii_lowercase())
    } else {
        None
    }
}

/// Extract domain name from an RFC 1928 SOCKS5 CONNECT / UDP ASSOCIATE request (ATYP = 0x03).
pub fn extract_socks5_host(payload: &[u8]) -> Option<String> {
    if payload.len() < 10 || payload[0] != 0x05 || payload[2] != 0x00 || payload[3] != 0x03 {
        return None;
    }
    if payload[1] != 0x01 && payload[1] != 0x03 {
        return None;
    }
    let dlen = payload[4] as usize;
    if dlen < 3 || 5 + dlen + 2 != payload.len() {
        return None;
    }
    let raw = &payload[5..5 + dlen];
    if raw.iter().all(|&b| is_valid_host_byte(b)) && raw.contains(&b'.') {
        Some(String::from_utf8_lossy(raw).to_ascii_lowercase())
    } else {
        None
    }
}

fn decode_dns_name(msg: &[u8], start: usize) -> Option<(String, usize)> {
    let mut pos = start;
    let mut out = String::new();
    let mut jumped = false;
    let mut next_pos = start;
    let mut jumps = 0;

    while pos < msg.len() {
        let len = msg[pos];
        if len == 0 {
            if !jumped {
                next_pos = pos + 1;
            }
            return Some((out, next_pos));
        }
        if (len & 0xC0) == 0xC0 {
            if pos + 1 >= msg.len() {
                return None;
            }
            let ptr = ((((len & 0x3F) as usize) << 8) | (msg[pos + 1] as usize)) as usize;
            if ptr >= msg.len() {
                return None;
            }
            if !jumped {
                next_pos = pos + 2;
            }
            jumped = true;
            pos = ptr;
            jumps += 1;
            if jumps > 16 {
                return None;
            }
            continue;
        }
        if (len & 0xC0) != 0 {
            return None;
        }
        pos += 1;
        let llen = len as usize;
        if pos + llen > msg.len() {
            return None;
        }
        if !out.is_empty() {
            out.push('.');
        }
        out.push_str(&String::from_utf8_lossy(&msg[pos..pos + llen]).to_ascii_lowercase());
        pos += llen;
    }
    None
}

/// Extract A / AAAA IP -> Domain mappings from a DNS response payload.
pub fn extract_dns_mappings(dns: &[u8]) -> Vec<DnsMapping> {
    let mut results = Vec::new();
    if dns.len() < 12 {
        return results;
    }
    let flags = u16::from_be_bytes([dns[2], dns[3]]);
    if (flags & 0x8000) == 0 || (flags & 0x000F) != 0 {
        return results;
    }
    let qdcount = u16::from_be_bytes([dns[4], dns[5]]);
    let ancount = u16::from_be_bytes([dns[6], dns[7]]);
    if ancount == 0 {
        return results;
    }

    let mut pos = 12usize;
    let mut primary_qname = String::new();
    for q in 0..qdcount {
        let Some((qname, next)) = decode_dns_name(dns, pos) else {
            return results;
        };
        if q == 0 && !qname.is_empty() {
            primary_qname = qname;
        }
        if next + 4 > dns.len() {
            return results;
        }
        pos = next + 4;
    }

    for _ in 0..ancount {
        let Some((rname, next)) = decode_dns_name(dns, pos) else {
            break;
        };
        if next + 10 > dns.len() {
            break;
        }
        let rtype = u16::from_be_bytes([dns[next], dns[next + 1]]);
        let rclass = u16::from_be_bytes([dns[next + 2], dns[next + 3]]);
        let rdlen = u16::from_be_bytes([dns[next + 8], dns[next + 9]]) as usize;
        let rdata_pos = next + 10;
        if rdata_pos + rdlen > dns.len() {
            break;
        }
        let domain = if !primary_qname.is_empty() {
            primary_qname.clone()
        } else {
            rname
        };

        if rclass == 1 && !domain.is_empty() {
            if rtype == 1 && rdlen == 4 {
                let addr = Ipv4Addr::new(
                    dns[rdata_pos],
                    dns[rdata_pos + 1],
                    dns[rdata_pos + 2],
                    dns[rdata_pos + 3],
                );
                results.push(DnsMapping {
                    ip: addr.to_string(),
                    domain,
                    is_fake_ip: is_fake_ipv4(addr),
                });
            } else if rtype == 28 && rdlen == 16 {
                let arr: [u8; 16] = dns[rdata_pos..rdata_pos + 16].try_into().unwrap();
                results.push(DnsMapping {
                    ip: Ipv6Addr::from(arr).to_string(),
                    domain,
                    is_fake_ip: false,
                });
            }
        }
        pos = rdata_pos + rdlen;
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dns_fake_ip_and_socks5_and_loopback() {
        let dns_pkt: &[u8] = &[
            0x12, 0x34, 0x81, 0x80, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00,
            3, b'a', b'p', b'i', 7, b'e', b'x', b'a', b'm', b'p', b'l', b'e', 3, b'c', b'o', b'm', 0,
            0x00, 0x01, 0x00, 0x01,
            0xc0, 0x0c, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x3c, 0x00, 0x04,
            198, 18, 0, 42,
        ];
        let maps = extract_dns_mappings(dns_pkt);
        assert_eq!(maps.len(), 1);
        assert_eq!(maps[0].domain, "api.example.com");
        assert_eq!(maps[0].ip, "198.18.0.42");
        assert!(maps[0].is_fake_ip);

        let mut s5 = vec![0x05, 0x01, 0x00, 0x03, 17];
        s5.extend_from_slice(b"Socks.Example.Net");
        s5.extend_from_slice(&443u16.to_be_bytes());
        assert_eq!(extract_socks5_host(&s5).as_deref(), Some("socks.example.net"));

        assert!(is_loopback_ip("127.0.0.1"));
        assert!(is_loopback_ip("::1"));
        assert!(!is_loopback_ip("198.18.0.1"));
    }
}
