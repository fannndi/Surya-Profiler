//! Runtime glue for the freq floor audit (impl [`Runtime`](super::Runtime)).
//!
//! Called from `supervise` every 3 s tick; the audit itself rate-limits to
//! its sampling interval. A screen-on floor held by MIUI is logged once per
//! episode and never fought (the overlay releases on its own); once MIUI
//! releases it (msm_performance floor == 0), a stale higher `scaling_min`
//! is repaired through `evaluate("freq_audit")` after the grace. Screen-off
//! drift is always enforced.

use super::super::Runtime;
use super::{desired_floors, live_floors, FloorAction, Observe};
use crate::daemon::observer;
use std::time::Instant;

impl Runtime {
    /// Profile floors with a pack-mtime cache: the adaptive QoS tick samples
    /// every 3 s and re-reading + re-parsing `profiles.json` each sample was
    /// pure disk IO for values that only change when the pack changes.
    pub(in crate::daemon) fn desired_floors_cached(
        &mut self,
        profile_id: &str,
    ) -> Option<super::Floors> {
        let mtime = super::super::mtime(&self.state_dir.join("profiles.json"));
        if let Some((cached_mtime, cached_profile, floors)) = &self.floor_cache {
            if *cached_mtime == mtime && cached_profile == profile_id {
                return *floors;
            }
        }
        let floors = desired_floors(&self.state_dir, profile_id);
        self.floor_cache = Some((mtime, profile_id.to_string(), floors));
        floors
    }

    /// Called from `supervise` every tick; the audit rate-limits itself.
    pub(in crate::daemon) fn freq_audit_tick(&mut self) {
        let cfg = self.config.get();
        if !cfg.freq_floor_audit || !cfg.enabled || self.restoring || !self.reconciled {
            return;
        }
        let now = Instant::now();
        if !self.floor_audit.due(now) {
            return;
        }
        // MIUI performance mode legitimately raises the floor — never fight it.
        if self.env.thermal_global_mode == Some(1)
            || self.env.thermal_perf_config.is_some_and(|v| v > 0)
        {
            if self.floor_audit.mark_yield() {
                self.log("floor audit: MIUI performance mode owns the CPU floor — yielding");
            }
            return;
        }
        let Some(active) = self.active.clone() else {
            return;
        };
        let qos_release_on = cfg.qos_release;
        let Some(desired) = self.desired_floors_cached(&active) else {
            return;
        };
        let live = live_floors();
        let high = live.little_khz > desired.little_khz || live.big_khz > desired.big_khz;

        // Screen-on: MIUI's floor is a bounded overlay (wake ~10 s, launch
        // ~40 s, then it releases). While `msm_performance` still holds a
        // floor, log once per episode and never fight. After the release
        // (floorless), a live min above the profile floor is a stale value
        // left behind by the boost; repair it through the normal grace.
        if self.screen_on {
            let external = observer::read_floors();
            let held = external.is_some_and(|f| f.little_khz > 0 || f.big_khz > 0);
            if held || external.is_none() {
                if high {
                    if self.floor_audit.note_holder() {
                        let owner = if qos_release_on {
                            "qos_release will clear it"
                        } else {
                            "not fighting it"
                        };
                        self.log(&format!(
                            "floor audit: MIUI holds the screen-on CPU floor {}/{} kHz (profile {active}, fg {:?}) — release expected; {owner}",
                            live.little_khz, live.big_khz, self.last_fg,
                        ));
                    }
                } else if self.floor_audit.holder_noted() {
                    self.log("floor audit: screen-on floor released back to the profile value");
                    self.floor_audit.reset();
                }
                return;
            }
            if high {
                if self.floor_audit.holder_noted() {
                    self.log(&format!(
                        "floor audit: screen-on floor released; live {}/{} kHz > profile {}/{} kHz (profile {active}) — reasserting",
                        live.little_khz, live.big_khz, desired.little_khz, desired.big_khz,
                    ));
                    self.floor_audit.reset();
                }
            } else {
                if self.floor_audit.holder_noted() {
                    self.log("floor audit: screen-on floor released back to the profile value");
                    self.floor_audit.reset();
                }
                return;
            }
        }

        // Screen-off: no interaction is possible, so a high floor here is
        // genuinely wrong (stuck hint / foreign tuner). Enforce ours.
        if high && !self.screen_on {
            self.log(&format!(
                "floor audit: live floor {}/{} kHz > profile floor {}/{} kHz (profile {active}, sconfig {:?})",
                live.little_khz, live.big_khz, desired.little_khz, desired.big_khz,
                self.env.thermal_sconfig,
            ));
        }
        match self.floor_audit.observe(Observe { high }, now) {
            FloorAction::None => {}
            FloorAction::Restored => {
                self.log("floor audit: floor back at the profile value");
            }
            FloorAction::Reassert => {
                if self.floor_audit.attempts() > 1 {
                    self.log(
                        "floor audit: floor still high after re-assert — external floor holder suspected",
                    );
                }
                self.log(&format!("floor audit: re-asserting the {active} floor"));
                self.evaluate("freq_audit", None);
            }
        }
    }
}
