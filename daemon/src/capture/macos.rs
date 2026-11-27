#![cfg(target_os = "macos")]

use super::{CaptureConfig, CaptureError, CaptureStats, PacketCapture};
use crate::model::{Direction, IfaceKind, PacketEvent};
use std::collections::HashMap;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_uchar, c_uint, c_void};
use std::ptr;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const DLT_NULL: c_int = 0;
const DLT_EN10MB: c_int = 1;
const DLT_RAW: c_int = 12;
const DLT_LOOP: c_int = 108;
const DLT_PKTAP: c_int = 149;

const PKTAP_IFXNAMESIZE: usize = 24;
const PKTAP_MAX_COMM_SIZE: usize = 17;
const PTH_TYPE_PACKET: u32 = 1;
const PTH_FLAG_DIR_OUT: u32 = 0x0000_0002;
const PTH_FLAG_V2_HDR: u32 = 0x0008_0000;
const PROC_PIDPATHINFO_MAXSIZE: usize = 4096;

#[repr(C)]
struct Timeval32 {
    tv_sec: i32,
    tv_usec: i32,
}

#[repr(C)]
struct PktapHeaderV1 {
    pth_length: u32,
    pth_type_next: u32,
    pth_dlt: u32,
    pth_ifname: [u8; PKTAP_IFXNAMESIZE],
    pth_flags: u32,
    pth_protocol_family: u32,
    pth_frame_pre_length: u32,
    pth_frame_post_length: u32,
    pth_pid: i32,
    pth_comm: [u8; PKTAP_MAX_COMM_SIZE],
    pth_pad1: u8,
    pth_trace_tag: u16,
    pth_svc: u32,
    pth_iftype: u16,
    pth_ifunit: u16,
    pth_epid: i32,
    pth_ecomm: [u8; PKTAP_MAX_COMM_SIZE],
    pth_pad2: u8,
    pth_pad3: u16,
    pth_flowid: u32,
    pth_ipproto: u32,
    pth_tstamp: Timeval32,
    pth_uuid: [u8; 16],
    pth_euuid: [u8; 16],
}

#[repr(C)]
struct PktapHeaderV2 {
    pth_length: u8,
    pth_uuid_offset: u8,
    pth_e_uuid_offset: u8,
    pth_ifname_offset: u8,
    pth_comm_offset: u8,
    pth_e_comm_offset: u8,
    pth_dlt: u16,
    pth_frame_pre_length: u16,
    pth_frame_post_length: u16,
    pth_iftype: u16,
    pth_ipproto: u16,
    pth_protocol_family: u32,
    pth_svc: u32,
    pth_flowid: u32,
    pth_pid: i32,
    pth_e_pid: i32,
    pth_flags: u32,
}

#[repr(C)]
struct PcapPkthdr {
    ts: libc::timeval,
    caplen: u32,
    len: u32,
}

#[repr(C)]
struct PcapStat {
    ps_recv: c_uint,
    ps_drop: c_uint,
    ps_ifdrop: c_uint,
}

extern "C" {
    fn pcap_create(source: *const c_char, errbuf: *mut c_char) -> *mut c_void;
    fn pcap_set_snaplen(p: *mut c_void, snaplen: c_int) -> c_int;
    fn pcap_set_promisc(p: *mut c_void, promisc: c_int) -> c_int;
    fn pcap_set_timeout(p: *mut c_void, to_ms: c_int) -> c_int;
    fn pcap_set_buffer_size(p: *mut c_void, buf_size: c_int) -> c_int;
    fn pcap_set_want_pktap(p: *mut c_void, want_pktap: c_int) -> c_int;
    fn pcap_activate(p: *mut c_void) -> c_int;
    fn pcap_datalink(p: *mut c_void) -> c_int;
    fn pcap_next_ex(
        p: *mut c_void,
        pkt_header: *mut *mut PcapPkthdr,
        pkt_data: *mut *const c_uchar,
    ) -> c_int;
    fn pcap_stats(p: *mut c_void, ps: *mut PcapStat) -> c_int;
    fn pcap_geterr(p: *mut c_void) -> *const c_char;
    fn pcap_close(p: *mut c_void);
    fn proc_pidpath(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
}

struct CachedApp {
    app_name: String,
    exec_path: String,
    cached_at: Instant,
}

pub struct MacOsPktapCapture {
    handle: *mut c_void,
    dlt: c_int,
    fallback_iface: String,
    pid_cache: HashMap<i32, CachedApp>,
    received_pkts: u64,
}

// Raw pcap_t pointer is owned exclusively by this struct and moved across threads only once.
unsafe impl Send for MacOsPktapCapture {}

impl MacOsPktapCapture {
    pub fn new() -> Self {
        Self {
            handle: ptr::null_mut(),
            dlt: 0,
            fallback_iface: String::new(),
            pid_cache: HashMap::with_capacity(512),
            received_pkts: 0,
        }
    }

    fn resolve_app(&mut self, pid: i32, comm: &str) -> (String, String) {
        if pid <= 0 {
            let fallback = if comm.is_empty() {
                "<kernel/unknown>".to_string()
            } else {
                comm.to_string()
            };
            return (fallback, String::new());
        }

        let now = Instant::now();
        if let Some(entry) = self.pid_cache.get(&pid) {
            if now.duration_since(entry.cached_at).as_secs() < 30 {
                return (entry.app_name.clone(), entry.exec_path.clone());
            }
        }

        let mut buf = vec![0u8; PROC_PIDPATHINFO_MAXSIZE];
        let ret = unsafe {
            proc_pidpath(
                pid,
                buf.as_mut_ptr() as *mut c_void,
                PROC_PIDPATHINFO_MAXSIZE as u32,
            )
        };

        let exec_path = if ret > 0 {
            let len = (ret as usize).min(buf.len());
            String::from_utf8_lossy(&buf[..len])
                .trim_end_matches('\0')
                .to_string()
        } else {
            String::new()
        };

        let app_name = extract_app_bundle(&exec_path, comm);
        if self.pid_cache.len() > 2048 {
            self.pid_cache.clear();
        }
        self.pid_cache.insert(
            pid,
            CachedApp {
                app_name: app_name.clone(),
                exec_path: exec_path.clone(),
                cached_at: now,
            },
        );
        (app_name, exec_path)
    }
}

impl Drop for MacOsPktapCapture {
    fn drop(&mut self) {
        self.stop();
    }
}

impl PacketCapture for MacOsPktapCapture {
    fn start(&mut self, config: &CaptureConfig) -> Result<(), CaptureError> {
        self.stop();
        self.fallback_iface = config.interface.clone();

        let c_iface = CString::new(config.interface.as_str())
            .map_err(|e| CaptureError::InitFailed(e.to_string()))?;
        let mut errbuf = [0 as c_char; 256];

        unsafe {
            let handle = pcap_create(c_iface.as_ptr(), errbuf.as_mut_ptr());
            if handle.is_null() {
                let msg = CStr::from_ptr(errbuf.as_ptr()).to_string_lossy().into_owned();
                return Err(CaptureError::InitFailed(msg));
            }
            pcap_set_snaplen(handle, config.snaplen);
            pcap_set_promisc(handle, 0);
            pcap_set_timeout(handle, config.read_timeout_ms);
            pcap_set_buffer_size(handle, config.buffer_size);
            if config.interface.starts_with("pktap") {
                pcap_set_want_pktap(handle, 1);
            }

            let rc = pcap_activate(handle);
            if rc < 0 {
                let msg = CStr::from_ptr(pcap_geterr(handle))
                    .to_string_lossy()
                    .into_owned();
                pcap_close(handle);
                if msg.to_ascii_lowercase().contains("permission") || libc::geteuid() != 0 {
                    return Err(CaptureError::PermissionDenied(msg));
                }
                return Err(CaptureError::InitFailed(msg));
            }

            self.dlt = pcap_datalink(handle);
            self.handle = handle;
        }
        Ok(())
    }

    fn next_event(&mut self) -> Result<Option<PacketEvent>, CaptureError> {
        if self.handle.is_null() {
            return Err(CaptureError::RuntimeError("capture not started".to_string()));
        }

        let mut hdr_ptr: *mut PcapPkthdr = ptr::null_mut();
        let mut data_ptr: *const c_uchar = ptr::null();
        let rc = unsafe { pcap_next_ex(self.handle, &mut hdr_ptr, &mut data_ptr) };

        match rc {
            0 => Ok(None), // timeout
            1 => {
                self.received_pkts += 1;
                let hdr = unsafe { &*hdr_ptr };
                let bytes = unsafe { std::slice::from_raw_parts(data_ptr, hdr.caplen as usize) };
                let ts_sec = if hdr.ts.tv_sec > 0 {
                    hdr.ts.tv_sec as i64
                } else {
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs() as i64)
                        .unwrap_or(0)
                };

                let mut ifname = self.fallback_iface.clone();
                let mut pid = 0i32;
                let mut epid = 0i32;
                let mut comm = String::new();
                let mut ecomm = String::new();
                let mut dir = Direction::Out;
                let mut wire_len = hdr.len as u64;
                let mut inner_dlt = self.dlt;
                let mut pre_len = 0usize;
                let mut frame = bytes;

                if self.dlt == DLT_PKTAP {
                    if bytes.len() < std::mem::size_of::<PktapHeaderV2>() {
                        return Ok(None);
                    }
                    let maybe_v1_flags = if bytes.len() >= std::mem::size_of::<PktapHeaderV1>() {
                        unsafe { (*(bytes.as_ptr() as *const PktapHeaderV1)).pth_flags }
                    } else {
                        0
                    };

                    if (maybe_v1_flags & PTH_FLAG_V2_HDR) != 0 {
                        let v2 = unsafe { &*(bytes.as_ptr() as *const PktapHeaderV2) };
                        let hlen = v2.pth_length as usize;
                        if hlen == 0 || hlen > bytes.len() {
                            return Ok(None);
                        }
                        inner_dlt = v2.pth_dlt as c_int;
                        pre_len = v2.pth_frame_pre_length as usize;
                        pid = v2.pth_pid;
                        epid = v2.pth_e_pid;
                        dir = if (v2.pth_flags & PTH_FLAG_DIR_OUT) != 0 {
                            Direction::Out
                        } else {
                            Direction::In
                        };
                        if v2.pth_ifname_offset > 0 && (v2.pth_ifname_offset as usize) < hlen {
                            ifname = read_cstr_slice(&bytes[v2.pth_ifname_offset as usize..hlen]);
                        }
                        if v2.pth_comm_offset > 0 && (v2.pth_comm_offset as usize) < hlen {
                            comm = read_cstr_slice(&bytes[v2.pth_comm_offset as usize..hlen]);
                        }
                        if v2.pth_e_comm_offset > 0 && (v2.pth_e_comm_offset as usize) < hlen {
                            ecomm = read_cstr_slice(&bytes[v2.pth_e_comm_offset as usize..hlen]);
                        }
                        frame = &bytes[hlen..];
                        wire_len = wire_len.saturating_sub(hlen as u64);
                    } else {
                        if bytes.len() < std::mem::size_of::<PktapHeaderV1>() {
                            return Ok(None);
                        }
                        let v1 = unsafe { &*(bytes.as_ptr() as *const PktapHeaderV1) };
                        let hlen = v1.pth_length as usize;
                        if hlen < std::mem::size_of::<PktapHeaderV1>()
                            || hlen > bytes.len()
                            || v1.pth_type_next != PTH_TYPE_PACKET
                        {
                            return Ok(None);
                        }
                        inner_dlt = v1.pth_dlt as c_int;
                        pre_len = v1.pth_frame_pre_length as usize;
                        pid = v1.pth_pid;
                        epid = v1.pth_epid;
                        dir = if (v1.pth_flags & PTH_FLAG_DIR_OUT) != 0 {
                            Direction::Out
                        } else {
                            Direction::In
                        };
                        ifname = read_cstr_slice(&v1.pth_ifname);
                        comm = read_cstr_slice(&v1.pth_comm);
                        ecomm = read_cstr_slice(&v1.pth_ecomm);
                        frame = &bytes[hlen..];
                        wire_len = wire_len.saturating_sub(hlen as u64);
                    }
                }

                let Some(ip_slice) = locate_ip_slice(frame, inner_dlt, pre_len) else {
                    return Ok(None);
                };

                let eff_pid = if epid > 0 { epid } else { pid };
                let eff_comm = if epid > 0 && !ecomm.is_empty() {
                    ecomm.as_str()
                } else {
                    comm.as_str()
                };
                let (app_name, exec_path) = self.resolve_app(eff_pid, eff_comm);
                let ifkind = IfaceKind::from_ifname(&ifname);

                Ok(Some(PacketEvent {
                    ts_sec,
                    ifname,
                    ifkind,
                    pid,
                    comm,
                    epid,
                    ecomm,
                    app_name,
                    exec_path,
                    direction: dir,
                    wire_len,
                    ip_payload: ip_slice.to_vec(),
                }))
            }
            -2 => Ok(None), // breakloop
            _ => {
                let msg = unsafe {
                    CStr::from_ptr(pcap_geterr(self.handle))
                        .to_string_lossy()
                        .into_owned()
                };
                Err(CaptureError::RuntimeError(msg))
            }
        }
    }

    fn stats(&self) -> CaptureStats {
        let mut out = CaptureStats {
            received_pkts: self.received_pkts,
            dropped_pkts: 0,
        };
        if !self.handle.is_null() {
            let mut ps = PcapStat {
                ps_recv: 0,
                ps_drop: 0,
                ps_ifdrop: 0,
            };
            if unsafe { pcap_stats(self.handle, &mut ps) } == 0 {
                out.dropped_pkts = ps.ps_drop as u64;
            }
        }
        out
    }

    fn stop(&mut self) {
        if !self.handle.is_null() {
            unsafe { pcap_close(self.handle) };
            self.handle = ptr::null_mut();
        }
    }
}

fn read_cstr_slice(raw: &[u8]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    String::from_utf8_lossy(&raw[..end]).into_owned()
}

fn extract_app_bundle(path: &str, fallback_comm: &str) -> String {
    if let Some(idx) = path.find(".app/") {
        let prefix = &path[..idx + 4];
        if let Some(slash) = prefix.rfind('/') {
            return prefix[slash + 1..].to_string();
        }
        return prefix.to_string();
    }
    if let Some(base) = path.rsplit('/').next() {
        if !base.is_empty() {
            return base.to_string();
        }
    }
    if !fallback_comm.is_empty() {
        fallback_comm.to_string()
    } else {
        "<kernel/unknown>".to_string()
    }
}

fn locate_ip_slice(frame: &[u8], dlt: c_int, pre_len: usize) -> Option<&[u8]> {
    if pre_len < frame.len() {
        let cand = &frame[pre_len..];
        if cand.len() >= 20 && ((cand[0] >> 4) == 4 || (cand[0] >> 4) == 6) {
            return Some(cand);
        }
    }
    match dlt {
        DLT_EN10MB => {
            if frame.len() <= 14 {
                return None;
            }
            let mut ethertype = u16::from_be_bytes([frame[12], frame[13]]);
            let mut off = 14usize;
            if ethertype == 0x8100 && frame.len() > 18 {
                ethertype = u16::from_be_bytes([frame[16], frame[17]]);
                off = 18;
            }
            if ethertype == 0x0800 || ethertype == 0x86DD {
                Some(&frame[off..])
            } else {
                None
            }
        }
        DLT_NULL | DLT_LOOP => frame.get(4..),
        DLT_RAW if frame.len() >= 20 => Some(frame),
        _ => None,
    }
}
