#![cfg(target_os = "windows")]

use super::{CaptureConfig, CaptureError, CaptureStats, PacketCapture};
use crate::model::PacketEvent;

/// Windows packet & process capture adapter implementing the unified `PacketCapture` trait.
///
/// Architecture (per docs/implementation-plan.md):
/// 1. ETW (`Microsoft-Windows-Kernel-Network`) supplies kernel-exact PID, process image path,
///    direction, 5-tuple, and byte counts across physical NICs, Wintun/TAP virtual NICs, and loopback.
/// 2. WinDivert (or Npcap) passive sniff supplies raw IP/TCP/UDP headers & payloads for
///    DNS / Fake-IP / TLS ClientHello SNI / HTTP Host / SOCKS5 domain extraction.
/// 3. Both streams correlate via canonical 5-tuple into `PacketEvent` for the shared Rust engine.
pub struct WindowsEtwCapture {
    running: bool,
    stats: CaptureStats,
}

impl WindowsEtwCapture {
    pub fn new() -> Self {
        Self {
            running: false,
            stats: CaptureStats::default(),
        }
    }
}

impl PacketCapture for WindowsEtwCapture {
    fn start(&mut self, _config: &CaptureConfig) -> Result<(), CaptureError> {
        // TODO(Phase 2-Win): Open ETW trace session on `Microsoft-Windows-Kernel-Network`
        // and start passive WinDivert/Npcap payload sniffer thread feeding an mpsc channel.
        self.running = true;
        Err(CaptureError::InitFailed(
            "Windows ETW + WinDivert adapter scaffolded; implement Win32 ETW session on Windows host"
                .to_string(),
        ))
    }

    fn next_event(&mut self) -> Result<Option<PacketEvent>, CaptureError> {
        if !self.running {
            return Ok(None);
        }
        Ok(None)
    }

    fn stats(&self) -> CaptureStats {
        self.stats.clone()
    }

    fn stop(&mut self) {
        self.running = false;
    }
}
