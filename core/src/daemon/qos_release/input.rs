//! Touch quiet-window state for the adaptive QoS release.
//!
//! The IRQ counter itself is read in `daemon::input`; this child impl owns
//! only the state derived from it, so `qos_release.rs` stays within the
//! production line cap.

use super::QosRelease;
use std::time::Instant;

impl QosRelease {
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
