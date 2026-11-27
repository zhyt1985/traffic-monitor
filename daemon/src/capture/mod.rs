use crate::model::PacketEvent;
use std::fmt;

#[cfg(target_os = "macos")]
pub mod macos;

#[cfg(target_os = "windows")]
pub mod windows;

#[derive(Debug, Clone)]
pub struct CaptureConfig {
    /// Interface specification (e.g. "pktap,all" on macOS, "all" on Windows)
    pub interface: String,
    /// Snapshot length in bytes (4096 is enough for DNS + TLS ClientHello SNI)
    pub snaplen: i32,
    /// Kernel ring buffer size in bytes (default 8 MiB)
    pub buffer_size: i32,
    /// Read timeout in milliseconds
    pub read_timeout_ms: i32,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            #[cfg(target_os = "macos")]
            interface: "pktap,all".to_string(),
            #[cfg(not(target_os = "macos"))]
            interface: "all".to_string(),
            snaplen: 4096,
            buffer_size: 8 * 1024 * 1024,
            read_timeout_ms: 200,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CaptureStats {
    pub received_pkts: u64,
    pub dropped_pkts: u64,
}

#[derive(Debug)]
pub enum CaptureError {
    PermissionDenied(String),
    InitFailed(String),
    RuntimeError(String),
    UnsupportedPlatform(String),
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied(m) => write!(f, "permission denied: {}", m),
            Self::InitFailed(m) => write!(f, "capture init failed: {}", m),
            Self::RuntimeError(m) => write!(f, "capture runtime error: {}", m),
            Self::UnsupportedPlatform(m) => write!(f, "unsupported platform: {}", m),
        }
    }
}

impl std::error::Error for CaptureError {}

/// Unified cross-platform packet capture trait.
/// macOS implements this via libpcap(pktap) + libproc;
/// Windows implements this via ETW(Microsoft-Windows-Kernel-Network) + WinDivert/Npcap.
pub trait PacketCapture: Send {
    fn start(&mut self, config: &CaptureConfig) -> Result<(), CaptureError>;
    fn next_event(&mut self) -> Result<Option<PacketEvent>, CaptureError>;
    fn stats(&self) -> CaptureStats;
    fn stop(&mut self);
}

pub fn create_platform_capture() -> Result<Box<dyn PacketCapture>, CaptureError> {
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(macos::MacOsPktapCapture::new()))
    }
    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(windows::WindowsEtwCapture::new()))
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Err(CaptureError::UnsupportedPlatform(
            "Only macOS and Windows are supported".to_string(),
        ))
    }
}
