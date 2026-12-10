//! The release state machine: sampling cadence, the safe grace, the
//! adaptive PSI/touch gates and the launch-burst window.

use super::{env_ms, Action, Observe, QosStats, LAUNCH_INTERVAL, PSI_RELEASE_MAX};
use std::time::{Duration, Instant};

pub struct QosRelease {
    interval: Duration,
    safe_interval: Duration,
    adaptive_interval: Duration,
    grace: Duration,
    quiet: Duration,
    adaptive: bool,
    /// Duration of the launch-burst window (0 = disabled).
    launch_window: Duration,
    /// Armed deadline while a launch-window burst is active.
    launch_until: Option<Instant>,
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
            env_ms("SURYAPROFILER_QOS_RELEASE_LAUNCH_MS", 20_000),
        )
    }

    /// Safe-mode constructor (both adaptive and safe cadences = `interval`).
    #[cfg(test)]
    pub fn with(interval: Duration, grace: Duration) -> Self {
        Self::with_intervals(
            interval,
            interval,
            grace,
            Duration::from_secs(3),
            Duration::from_secs(0),
        )
    }

    /// Adaptive-capable constructor for tests and the host E2E.
    #[cfg(test)]
    pub fn with_adaptive(interval: Duration, grace: Duration, quiet: Duration) -> Self {
        Self::with_intervals(interval, interval, grace, quiet, Duration::from_secs(0))
    }

    /// Full constructor for tests that exercise the launch window.
    #[cfg(test)]
    pub fn with_launch_window(
        safe_interval: Duration,
        adaptive_interval: Duration,
        grace: Duration,
        quiet: Duration,
        launch_window: Duration,
    ) -> Self {
        Self::with_intervals(
            safe_interval,
            adaptive_interval,
            grace,
            quiet,
            launch_window,
        )
    }

    fn with_intervals(
        safe_interval: Duration,
        adaptive_interval: Duration,
        grace: Duration,
        quiet: Duration,
        launch_window: Duration,
    ) -> Self {
        QosRelease {
            interval: safe_interval,
            safe_interval,
            adaptive_interval,
            grace,
            quiet,
            adaptive: false,
            launch_window,
            launch_until: None,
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

    /// Arm the launch-burst window (called on a real foreground change while
    /// the panel is on and unlocked). Re-arming on every change is intended:
    /// back-to-back app switches keep the fast cadence alive. A disabled
    /// window (0 ms) is a no-op.
    pub fn note_launch(&mut self, now: Instant) {
        if self.launch_window > Duration::ZERO {
            self.launch_until = Some(now + self.launch_window);
        }
    }

    /// Rate gate: at most one observation per current `interval`. While the
    /// launch window is armed the interval drops to [`LAUNCH_INTERVAL`] in
    /// both modes; the armed deadline (not the observation) expires it.
    pub fn due(&mut self, now: Instant) -> bool {
        let interval = if self.launch_until.is_some_and(|deadline| now < deadline) {
            LAUNCH_INTERVAL
        } else {
            self.launch_until = None;
            self.interval
        };
        if self
            .last_run
            .is_some_and(|t| now.duration_since(t) < interval)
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
        self.launch_until = None;
    }

    fn reset_episode(&mut self) {
        self.last_ext = None;
        self.high_since = None;
    }

    /// Test-only read of the rolling counters (the field is private).
    #[cfg(test)]
    pub(crate) fn stats(&self) -> QosStats {
        self.stats
    }

    /// Feed the live touchscreen IRQ count. The first read and every change
    /// restart the quiet window; `None` (missing signal) clears it so the
    /// adaptive path fails closed to the safe grace.
    pub fn observe_touch(&mut self, count: Option<u64>, now: Instant) {
        if let Some(count) = count {
            if self.touch_count != Some(count) {
                self.touch_count = Some(count);
                self.last_touch = Some(now);
            }
        } else {
            self.touch_count = None;
            self.last_touch = None;
        }
    }
}
