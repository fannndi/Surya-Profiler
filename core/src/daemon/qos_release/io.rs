//! Guarded IO helpers for the QoS release.
//!
//! `write_release` is the one deliberate exception to the `msm_performance`
//! write ban; the read-only signals (`load1`, PSI) are shared by the safe and
//! adaptive state machines. Keeping this out of `qos_release.rs` preserves
//! the 300-line production cap without moving logic.

use super::{MSM_MIN_PATH, RELEASE_VALUE};
use std::time::Duration;

pub(super) fn env_ms(name: &str, default_ms: u64) -> Duration {
    Duration::from_millis(
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default_ms)
            .clamp(100, 600_000),
    )
}

/// The one deliberate exception to the `msm_performance` write ban. The path
/// and value are constants; there is no caller-controlled input.
pub fn write_release() -> Result<(), String> {
    crate::engine::probe::write(MSM_MIN_PATH, RELEASE_VALUE)
}

/// Live `load1` from `/proc/loadavg` (read-only). `None` on a host fixture
/// without the node; the other guards still apply there.
pub fn load1() -> Option<f32> {
    crate::engine::probe::read("/proc/loadavg")
        .and_then(|s| s.split_whitespace().next()?.parse().ok())
}

/// Live PSI CPU `some avg10` (read-only). `None` without CONFIG_PSI.
pub fn psi_cpu_some() -> Option<f32> {
    crate::engine::probe::read("/proc/pressure/cpu")
        .and_then(|s| crate::engine::env::parse_psi_some_avg10(&s))
}
