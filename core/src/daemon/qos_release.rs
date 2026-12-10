//! Opt-in release of a stale MIUI CPU floor.
//!
//! MIUI's per-CPU `msm_performance.cpu_min_freq` is a soft QoS notifier
//! (`perf_adjust_notify()` -> `cpufreq_verify_within_limits()`), not a hard
//! lock. It is normally written by the root QTI perf HAL on screen-on/wake
//! and can remain high long after the boost window even while the device is
//! idle. The kernel source is in `drivers/soc/qcom/msm_performance.c` on the
//! audit kernel.
//!
//! This module is the *only* place allowed to write that node. It writes
//! `cpu_min_freq` only, to zero, after either:
//! - **safe mode**: the value has been high and unchanged for 60 s; or
//! - **adaptive mode**: the floor is high, the touchscreen has been quiet
//!   for 3 s, and PSI CPU pressure is low. A recent touch keeps MIUI's boost;
//!   the value may change freely (touch, not the value, is the gate).
//!
//! It never touches `cpu_max_freq`, `sched_boost`, `cpu_boost` or thermal.
//! The normal catalog guard still rejects `msm_performance` for every
//! profile.
//!
//! **Launch window**: MIUI's app-launch boost (~40 s observed) outlasts the
//! launch itself. When the foreground app changes, the sampler drops to a
//! 1 s cadence for a short window (default 20 s) so the adaptive release
//! lands right after the launch settles instead of a full sample interval
//! later. The window only changes *when* the state machine looks; the
//! PSI/touch gates and the safe grace still decide *whether* to release.
//!
//! The driver rejects a string with a trailing space (`EINVAL`), so
//! [`RELEASE_VALUE`] must stay exactly eight `cpu:0` pairs without one.

use std::time::Duration;

/// The only msm_performance node this daemon may write.
pub const MSM_MIN_PATH: &str = "/sys/module/msm_performance/parameters/cpu_min_freq";

/// All CPUs at zero; no trailing space (the driver returns EINVAL for one).
pub const RELEASE_VALUE: &str = "0:0 1:0 2:0 3:0 4:0 5:0 6:0 7:0";

/// Adaptive-release PSI ceiling (percent): above this the CPU is contended,
/// so MIUI's floor is left alone until pressure drops.
pub const PSI_RELEASE_MAX: f32 = 5.0;

/// Sampling cadence while the launch window is armed, in both modes.
pub const LAUNCH_INTERVAL: Duration = Duration::from_secs(1);

/// One observation fed to the state machine.
pub struct Observe {
    /// Live `msm_performance.cpu_min_freq` per-policy values (kHz).
    pub external: Option<(u32, u32)>,
    /// The active profile's requested per-policy floor (kHz).
    pub desired: (u32, u32),
    /// Screen/unlock/profile/scenario/load guards passed.
    pub allowed: bool,
    /// Time since the last touchscreen IRQ change. `None` when the input
    /// signal is unavailable (adaptive mode falls back to the safe grace).
    pub quiet: Option<Duration>,
    /// Live PSI CPU `some avg10`. `None` when PSI is unavailable.
    pub psi_cpu_some: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    /// The floor is stale (safe grace elapsed, or adaptive quiet + low PSI).
    Release,
}

/// Rolling counters for the operator log. Only allowed observations count:
/// a Game/video/camera episode keeps MIUI's boost on purpose and must not
/// dilute the duty-cycle number.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct QosStats {
    pub samples: u64,
    pub low_samples: u64,
    pub writes: u64,
}

mod state;
pub use state::QosRelease;

mod io;
use io::env_ms;
pub use io::{load1, psi_cpu_some, write_release};

mod runtime;

#[cfg(test)]
mod tests;
