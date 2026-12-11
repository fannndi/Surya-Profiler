//! Opt-in interaction-scoped schedtune boost (experimental, default off).
//!
//! MIUI's own touch burst (`cpu_boost` input boost, hint `0x1087`) covers
//! millisecond bursts with *floors*. This module adds the load-following
//! half for **sustained** scroll sessions: while the touchscreen is active
//! in idle/browse use, `/dev/stune/top-app/schedtune.boost` rises to a
//! small level so frequency and task placement follow the UI load instead
//! of a floor, and falls back to the pack value (0) 3 s after the last
//! touch.
//!
//! Guards mirror the QoS release: never for Game/sleep profiles,
//! game-mapped apps, video/camera/phone/split scenarios or thermal yields;
//! the main loop refreshes them every supervisor tick (they change slowly).
//! A live nonzero boost is MIUI's own — the worker stands down for the
//! whole touch episode instead of fighting it. Because the node is a
//! cataloged pack parameter, every profile apply, reconcile and Service
//! OFF restore already recovers a crash leftover; no extra hold file.
//!
//! The touch signal is the `NVT-ts` IRQ sum (`daemon::input`), polled
//! every ~250 ms by a dedicated light thread: the 3 s supervisor is far
//! too slow to catch a scroll session, and the poll only runs while the
//! feature is enabled.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The only node this module writes (a cataloged pack parameter).
pub const BOOST_PATH: &str = "/dev/stune/top-app/schedtune.boost";
/// Released value: every profile declares `stune.top-app.boost = 0`.
pub const RELEASED: u32 = 0;
/// Default engagement level (0..=100 kernel range; conservative bias).
pub const DEFAULT_LEVEL: u32 = 10;
/// Quiet window after the last touch (same semantics as the QoS release).
pub const QUIET: Duration = Duration::from_secs(3);

/// One decision of the state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    /// Rising touch edge + allowed: write the boost level (after the
    /// caller's live-value stand-down check).
    Engage(u32),
    /// Disengaged (quiet, disallowed or lost signal): write the released
    /// value once.
    Release,
}

pub struct StuneBoost {
    level: u32,
    engaged: bool,
    /// One engagement attempt per touch episode (a quiet-gap closes it).
    attempted: bool,
    last_count: Option<u64>,
    last_touch: Option<Instant>,
}

impl StuneBoost {
    pub fn new(level: u32) -> Self {
        StuneBoost {
            level,
            engaged: false,
            attempted: false,
            last_count: None,
            last_touch: None,
        }
    }

    pub fn engaged(&self) -> bool {
        self.engaged
    }

    pub fn level(&self) -> u32 {
        self.level
    }

    /// The glue decided not to engage (MIUI boost live, write failed):
    /// drop the optimistic `engaged` so the episode's Release never fires
    /// and MIUI's value stays untouched. No retry until the next episode.
    pub fn abandon(&mut self) {
        self.engaged = false;
    }

    /// Feed one observation. `allowed` comes from the main-loop guards
    /// (refreshed every 3 s — they change slowly); `touch_count` is fresh.
    pub fn observe(&mut self, touch_count: Option<u64>, allowed: bool, now: Instant) -> Action {
        if let Some(count) = touch_count {
            if self.last_count.is_none() {
                // The first read only establishes the baseline: the count
                // may have changed long before the worker started.
                self.last_count = Some(count);
            } else if self.last_count != Some(count) {
                self.last_count = Some(count);
                self.last_touch = Some(now);
            }
        } else {
            // Signal lost while engaged: fail closed to the pack value.
            self.last_count = None;
            self.last_touch = None;
        }
        let touching = self
            .last_touch
            .is_some_and(|t| now.duration_since(t) < QUIET);
        if !touching {
            // The quiet gap closed the episode: a new one may engage again.
            self.attempted = false;
        }

        if self.engaged {
            if !allowed || !touching {
                self.engaged = false;
                return Action::Release;
            }
            return Action::None;
        }
        if allowed && touching && !self.attempted {
            self.attempted = true;
            self.engaged = true;
            return Action::Engage(self.level);
        }
        Action::None
    }
}

/// Guards + enable flag shared from the main loop (they change slowly).
pub struct Share {
    enabled: AtomicBool,
    allowed: AtomicBool,
}

impl Share {
    pub fn new() -> Self {
        Share {
            enabled: AtomicBool::new(false),
            allowed: AtomicBool::new(false),
        }
    }

    pub fn set(&self, enabled: bool, allowed: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
        self.allowed.store(allowed, Ordering::Relaxed);
    }

    fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    fn allowed(&self) -> bool {
        self.allowed.load(Ordering::Relaxed)
    }
}

impl Default for Share {
    fn default() -> Self {
        Self::new()
    }
}

mod io;
mod runtime;

#[cfg(test)]
mod tests;
