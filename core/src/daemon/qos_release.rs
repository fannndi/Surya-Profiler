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
//! The driver rejects a string with a trailing space (`EINVAL`), so
//! [`RELEASE_VALUE`] must stay exactly eight `cpu:0` pairs without one.

use std::time::{Duration, Instant};

/// The only msm_performance node this daemon may write.
pub const MSM_MIN_PATH: &str = "/sys/module/msm_performance/parameters/cpu_min_freq";

/// All CPUs at zero; no trailing space (the driver returns EINVAL for one).
pub const RELEASE_VALUE: &str = "0:0 1:0 2:0 3:0 4:0 5:0 6:0 7:0";

/// Adaptive-release PSI ceiling (percent): above this the CPU is contended,
/// so MIUI's floor is left alone until pressure drops.
pub const PSI_RELEASE_MAX: f32 = 5.0;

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

pub struct QosRelease {
    interval: Duration,
    safe_interval: Duration,
    adaptive_interval: Duration,
    grace: Duration,
    quiet: Duration,
    adaptive: bool,
    last_run: Option<Instant>,
    last_ext: Option<(u32, u32)>,
    high_since: Option<Instant>,
    next_release: Option<Instant>,
    stats: QosStats,
    stats_since: Option<Instant>,
    /// Last touchscreen IRQ count/time for adaptive mode. `None` until the
    /// first read; `last_touch = None` means the signal is unavailable.
    touch_count: Option<u64>,
    last_touch: Option<Instant>,
}

impl QosRelease {
    pub fn new() -> Self {
        Self::with_intervals(
            env_ms("SURYAPROFILER_QOS_RELEASE_INTERVAL_MS", 15_000),
            env_ms("SURYAPROFILER_QOS_RELEASE_ADAPTIVE_INTERVAL_MS", 3_000),
            env_ms("SURYAPROFILER_QOS_RELEASE_GRACE_MS", 60_000),
            env_ms("SURYAPROFILER_QOS_RELEASE_QUIET_MS", 3_000),
        )
    }

    /// Safe-mode constructor (both adaptive and safe cadences = `interval`).
    #[cfg(test)]
    pub fn with(interval: Duration, grace: Duration) -> Self {
        Self::with_intervals(interval, interval, grace, Duration::from_secs(3))
    }

    /// Adaptive-capable constructor for tests and the host E2E.
    #[cfg(test)]
    pub fn with_adaptive(interval: Duration, grace: Duration, quiet: Duration) -> Self {
        Self::with_intervals(interval, interval, grace, quiet)
    }

    fn with_intervals(
        safe_interval: Duration,
        adaptive_interval: Duration,
        grace: Duration,
        quiet: Duration,
    ) -> Self {
        QosRelease {
            interval: safe_interval,
            safe_interval,
            adaptive_interval,
            grace,
            quiet,
            adaptive: false,
            last_run: None,
            last_ext: None,
            high_since: None,
            next_release: None,
            stats: QosStats::default(),
            stats_since: None,
            touch_count: None,
            last_touch: None,
        }
    }

    /// Switch modes. Returns true when the mode changed (the caller should
    /// restart the touch quiet timer); a switch resets the episode/backoff.
    pub fn set_adaptive(&mut self, adaptive: bool) -> bool {
        if self.adaptive == adaptive {
            return false;
        }
        self.adaptive = adaptive;
        self.interval = if adaptive {
            self.adaptive_interval
        } else {
            self.safe_interval
        };
        self.reset();
        true
    }

    pub fn adaptive(&self) -> bool {
        self.adaptive
    }

    /// Rate gate: at most one observation per current `interval`.
    pub fn due(&mut self, now: Instant) -> bool {
        if self
            .last_run
            .is_some_and(|t| now.duration_since(t) < self.interval)
        {
            return false;
        }
        self.last_run = Some(now);
        true
    }

    /// Feed one observation. `None` when nothing should be written.
    pub fn observe(&mut self, o: Observe, now: Instant) -> Action {
        if !o.allowed {
            self.reset_episode();
            return Action::None;
        }
        let Some(ext) = o.external else {
            self.reset_episode();
            return Action::None;
        };
        self.stats.samples += 1;
        if self.stats_since.is_none() {
            self.stats_since = Some(now);
        }
        let high = ext.0 > o.desired.0 || ext.1 > o.desired.1;
        if !high {
            self.stats.low_samples += 1;
            self.reset_episode();
            self.next_release = None;
            return Action::None;
        }
        if self.adaptive {
            // A recent touch keeps MIUI's boost; a contended CPU keeps it
            // too. Both are soft gates: the next tick re-checks without
            // resetting the episode.
            if let (Some(quiet), Some(psi)) = (o.quiet, o.psi_cpu_some) {
                if psi >= PSI_RELEASE_MAX || quiet < self.quiet {
                    return Action::None;
                }
                if self.next_release.is_some_and(|t| now < t) {
                    return Action::None;
                }
                return Action::Release;
            }
            // Input or PSI unavailable: fall through to the safe grace
            // rather than releasing blindly.
        }
        if self.last_ext != Some(ext) {
            // A new boost value (wake/launch or a re-apply) restarts the
            // grace; a changed value is by definition not stale. Keep a
            // failed-release backoff armed across the value change.
            self.last_ext = Some(ext);
            self.high_since = Some(now);
            return Action::None;
        }
        if self.next_release.is_some_and(|t| now < t) {
            return Action::None;
        }
        let Some(since) = self.high_since else {
            self.high_since = Some(now);
            return Action::None;
        };
        if now.duration_since(since) < self.grace {
            return Action::None;
        }
        Action::Release
    }

    /// Result of the write. A failed release backs off for five minutes; a
    /// successful accepted write resets the episode (a later MIUI re-apply
    /// is released again after the grace/quiet window).
    pub fn note_result(&mut self, ok: bool, now: Instant) {
        self.high_since = None;
        self.last_ext = None;
        if ok {
            self.stats.writes += 1;
            self.next_release = None;
        } else {
            self.next_release = Some(now + Duration::from_secs(300));
        }
    }

    /// Safe grace in whole seconds (used by the five-minute summary).
    pub fn grace_secs(&self) -> u64 {
        self.grace.as_secs()
    }

    /// Time since the last touchscreen IRQ change; `None` without a signal.
    /// The touch state itself lives in the child `input` impl.
    pub fn quiet(&self, now: Instant) -> Option<Duration> {
        self.last_touch.map(|t| now.duration_since(t))
    }

    /// Adaptive quiet window in whole seconds.
    pub fn quiet_secs(&self) -> u64 {
        self.quiet.as_secs()
    }

    /// Five-minute duty-cycle summary. Returns `None` before the window
    /// closes or when no allowed sample was seen; a returned summary resets
    /// the counters.
    pub fn summary(&mut self, now: Instant) -> Option<QosStats> {
        let since = self.stats_since?;
        if now.duration_since(since) < Duration::from_secs(300) {
            return None;
        }
        self.stats_since = Some(now);
        let stats = self.stats;
        self.stats = QosStats::default();
        (stats.samples > 0).then_some(stats)
    }

    /// Clear the episode, the backoff and the rolling stats. Used when the
    /// feature is toggled off or the service is restoring, so a re-enable
    /// cannot release from a stale timer or report a stale five-minute
    /// window.
    pub fn reset(&mut self) {
        self.last_run = None;
        self.last_ext = None;
        self.high_since = None;
        self.next_release = None;
        self.stats = QosStats::default();
        self.stats_since = None;
        self.touch_count = None;
        self.last_touch = None;
    }

    fn reset_episode(&mut self) {
        self.last_ext = None;
        self.high_since = None;
    }
}

mod input;
mod io;
use io::env_ms;
pub use io::{load1, psi_cpu_some, write_release};

mod runtime;

#[cfg(test)]
mod tests;
