//! Runtime glue for the opt-in stune boost: guard refresh on the
//! supervisor loop + the dedicated 250 ms touch-poll worker.

use super::io::{ensure_level, level_from_env, poll_ms, read_level};
use super::{Action, Share, StuneBoost, RELEASED};
use crate::daemon::observer::Scenario;
use crate::daemon::{input, DaemonConfig, Publisher, Runtime};
use std::sync::Arc;
use std::time::{Duration, Instant};

impl Runtime {
    /// Refresh the shared guards every supervisor tick. The worker only
    /// polls the touch signal while enabled, so a disabled feature costs
    /// one 1 s sleep per loop and zero file reads.
    pub(in crate::daemon) fn stune_boost_tick(&mut self) {
        let cfg = self.config.get();
        let enabled = cfg.stune_boost && cfg.enabled && !self.restoring && self.reconciled;
        let allowed = enabled && self.allowed_for_boost(cfg);
        if enabled && !self.stune_spawned {
            self.stune_spawned = true;
            spawn_worker(self.publisher.clone(), self.stune_share.clone());
            self.log("stune boost: worker started (opt-in)");
        }
        self.stune_share.set(enabled, allowed);
    }

    /// The guard set mirrors the QoS release (minus the PSI/load gates:
    /// the touch episode itself is the trigger and the release window).
    fn allowed_for_boost(&self, cfg: &DaemonConfig) -> bool {
        if !self.screen_on || self.locked {
            return false;
        }
        if matches!(self.active.as_deref(), Some("game") | Some("sleep")) {
            return false;
        }
        if self.env.thermal_global_mode == Some(1)
            || self.env.thermal_perf_config.is_some_and(|v| v > 0)
            || self
                .env
                .thermal_sconfig
                .is_some_and(crate::engine::thermal_scenario::is_yield)
        {
            return false;
        }
        if !matches!(self.scenario, Scenario::Idle | Scenario::Browsing) {
            return false;
        }
        if let Some(fg) = self.last_fg.as_deref() {
            if cfg.effective_app_map().get(fg).is_some_and(|p| p == "game") {
                return false;
            }
        }
        true
    }
}

fn spawn_worker(publisher: Arc<Publisher>, share: Arc<Share>) {
    let _ = std::thread::Builder::new()
        .name("stune-boost".into())
        .spawn(move || worker(publisher, share));
}

fn worker(publisher: Arc<Publisher>, share: Arc<Share>) {
    let mut st = StuneBoost::new(level_from_env());
    loop {
        if !share.enabled() {
            if st.engaged() {
                // A toggle-off mid-episode still restores the pack value.
                match ensure_level(RELEASED) {
                    Ok(_) => publisher.log("stune boost: released (feature off)"),
                    Err(e) => publisher.log(&format!("stune boost release failed: {e}")),
                }
                st = StuneBoost::new(st.level());
            }
            std::thread::sleep(Duration::from_secs(1));
            continue;
        }
        let now = Instant::now();
        let action = st.observe(input::read_touch_count(), share.allowed(), now);
        match action {
            Action::Engage(level) => {
                // A live nonzero boost is MIUI's own: stand down for this
                // episode (no retry until the next rising edge).
                match read_level() {
                    Some(0) => match ensure_level(level) {
                        Ok(wrote) => {
                            if wrote {
                                publisher
                                    .log(&format!("stune boost: engaged level {level} (touch)"));
                            }
                        }
                        Err(e) => {
                            publisher.log(&format!("stune boost engage failed: {e}"));
                            st.abandon();
                        }
                    },
                    other => {
                        publisher.log(&format!(
                            "stune boost: live boost {other:?} is not ours; standing down"
                        ));
                        st.abandon();
                    }
                }
            }
            Action::Release => match ensure_level(RELEASED) {
                Ok(wrote) => {
                    if wrote {
                        publisher.log("stune boost: released (pack value)");
                    }
                }
                Err(e) => {
                    publisher.log(&format!("stune boost release failed: {e}"));
                    // ensure_level rewrites on the next mismatch; no state
                    // reset needed — the next episode starts clean.
                }
            },
            Action::None => {}
        }
        std::thread::sleep(Duration::from_millis(poll_ms()));
    }
}
