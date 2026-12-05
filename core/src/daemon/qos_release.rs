//! Opt-in release of a stale MIUI CPU floor.
//!
//! MIUI's per-CPU `msm_performance.cpu_min_freq` is a soft QoS notifier
//! (`perf_adjust_notify()` -> `cpufreq_verify_within_limits()`), not a hard
//! lock. It is normally written by the perf HAL on screen-on/wake and can
//! remain at 1612800/1843200 long after the boost window even while the
//! device is idle. The kernel source is in
//! `drivers/soc/qcom/msm_performance.c` on the audit kernel.
//!
//! This module is the *only* place allowed to write that node. It writes
//! `cpu_min_freq` only, to zero, after the value has been high and unchanged
//! for a grace period. It never touches `cpu_max_freq`, `sched_boost`,
//! `cpu_boost` or thermal. The normal catalog guard still rejects
//! `msm_performance` for every profile.
//!
//! The driver rejects a string with a trailing space (`EINVAL`), so
//! [`RELEASE_VALUE`] must stay exactly eight `cpu:0` pairs without one.

use std::time::{Duration, Instant};

/// The only msm_performance node this daemon may write.
pub const MSM_MIN_PATH: &str = "/sys/module/msm_performance/parameters/cpu_min_freq";

/// All CPUs at zero; no trailing space (the driver returns EINVAL for one).
pub const RELEASE_VALUE: &str = "0:0 1:0 2:0 3:0 4:0 5:0 6:0 7:0";

/// One observation fed to the state machine.
pub struct Observe {
    /// Live `msm_performance.cpu_min_freq` per-policy values (kHz).
    pub external: Option<(u32, u32)>,
    /// The active profile's requested per-policy floor (kHz).
    pub desired: (u32, u32),
    /// Screen/unlock/profile/scenario/load guards passed.
    pub allowed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    /// The floor has been high and unchanged for the grace period.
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
    grace: Duration,
    last_run: Option<Instant>,
    last_ext: Option<(u32, u32)>,
    high_since: Option<Instant>,
    next_release: Option<Instant>,
    stats: QosStats,
    stats_since: Option<Instant>,
}

impl QosRelease {
    pub fn new() -> Self {
        Self::with(
            env_ms("SURYAPROFILER_QOS_RELEASE_INTERVAL_MS", 15_000),
            env_ms("SURYAPROFILER_QOS_RELEASE_GRACE_MS", 60_000),
        )
    }

    pub fn with(interval: Duration, grace: Duration) -> Self {
        QosRelease {
            interval,
            grace,
            last_run: None,
            last_ext: None,
            high_since: None,
            next_release: None,
            stats: QosStats::default(),
            stats_since: None,
        }
    }

    /// Rate gate: at most one observation per `interval`.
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
    /// successful one resets the episode (a later MIUI re-apply starts a new
    /// stale window and is released again after the grace).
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

    /// Grace in whole seconds (used by the five-minute operator summary).
    pub fn grace_secs(&self) -> u64 {
        self.grace.as_secs()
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
    }

    fn reset_episode(&mut self) {
        self.last_ext = None;
        self.high_since = None;
    }
}

fn env_ms(name: &str, default_ms: u64) -> Duration {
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

mod runtime;

#[cfg(test)]
mod tests;
