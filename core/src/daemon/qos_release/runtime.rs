//! Runtime glue for the opt-in stale MIUI QoS release.

use super::{load1, psi_cpu_some, write_release, Action, Observe};
use crate::daemon::observer::{self, Scenario};
use crate::daemon::{input, DaemonConfig, Runtime};
use std::time::Instant;

impl Runtime {
    /// A real foreground change while the panel is on: arm the launch-burst
    /// window so the release state machine samples every 1 s for a short
    /// time. Guards mirror `release_allowed`'s *hard* exclusions (service,
    /// restore, game/sleep profiles, game-mapped package); the remaining
    /// scenario/thermal/load guards still gate every observation in
    /// `release_allowed`.
    pub(in crate::daemon) fn qos_release_launch(&mut self, pkg: &str) {
        let cfg = self.config.get();
        if !cfg.qos_release || !cfg.enabled || self.restoring {
            return;
        }
        if matches!(self.active.as_deref(), Some("game") | Some("sleep")) {
            return;
        }
        if cfg
            .effective_app_map()
            .get(pkg)
            .is_some_and(|p| p == "game")
        {
            return;
        }
        self.qos_release.note_launch(Instant::now());
        self.log(&format!("qos release: launch window armed ({pkg})"));
    }

    pub(in crate::daemon) fn qos_release_tick(&mut self) {
        let cfg = self.config.get();
        if !cfg.qos_release || !cfg.enabled || self.restoring || !self.reconciled {
            // A toggle off/on or a restore must not leave a stale episode
            // timer or a stale five-minute stats window behind.
            self.qos_release.reset();
            return;
        }
        let now = Instant::now();
        let adaptive_on = cfg.qos_release_adaptive;
        self.qos_release.set_adaptive(adaptive_on);
        if !self.qos_release.due(now) {
            return;
        }
        let Some(active) = self.active.clone() else {
            return;
        };
        let Some(desired) = self.desired_floors_cached(&active) else {
            return;
        };
        // Fresh immutable borrow: the cache write ended the tick's first one.
        let cfg = self.config.get();
        let external = observer::read_floors().map(|f| (f.little_khz, f.big_khz));
        self.qos_release
            .observe_touch(input::read_touch_count(), now);
        let quiet = self.qos_release.quiet(now);
        let psi = psi_cpu_some();
        let adaptive_ready = adaptive_on && quiet.is_some() && psi.is_some();
        let allowed = release_allowed(self, cfg, &active, adaptive_ready);
        let action = self.qos_release.observe(
            Observe {
                external,
                desired: (desired.little_khz, desired.big_khz),
                allowed,
                quiet,
                psi_cpu_some: psi,
            },
            now,
        );
        if action == Action::Release {
            let before = external
                .map(|(l, b)| format!("{l}/{b}"))
                .unwrap_or_else(|| "?".into());
            match write_release() {
                Ok(()) => {
                    // The write was accepted. A read-back that is high again
                    // means the perf HAL re-applied its hint between our
                    // write and the read; that is not a failed write and must
                    // not arm the five-minute backoff. The next observation
                    // starts a fresh grace/quiet window and retries.
                    let after = observer::read_floors();
                    self.qos_release.note_result(true, now);
                    if after.is_some_and(|f| f.little_khz == 0 && f.big_khz == 0) {
                        self.log(&format!(
                            "qos release: stale MIUI floor {before} kHz -> 0 (profile {active}, {})",
                            mode_label(&self.qos_release)
                        ));
                    } else {
                        let after = after
                            .map(|f| format!("{}/{}", f.little_khz, f.big_khz))
                            .unwrap_or_else(|| "?".into());
                        self.log(&format!(
                            "qos release: write accepted but the floor is {after} kHz again; retrying after the {}",
                            mode_label(&self.qos_release)
                        ));
                    }
                }
                Err(e) => {
                    self.qos_release.note_result(false, now);
                    self.log(&format!("qos release failed: {e}"));
                }
            }
        }
        if let Some(s) = self.qos_release.summary(now) {
            let pct = s.low_samples * 100 / s.samples;
            self.log(&format!(
                "qos release: floor low {pct}% of {} samples ({} writes, {})",
                s.samples,
                s.writes,
                mode_label(&self.qos_release)
            ));
        }
    }
}

fn mode_label(q: &super::QosRelease) -> String {
    if q.adaptive() {
        format!("adaptive {} s quiet", q.quiet_secs())
    } else {
        format!("{} s grace", q.grace_secs())
    }
}

/// Screen/profile/scenario/load guards. A mapped Game app or a camera/phone
/// scenario keeps MIUI's floor; only idle/browse-like use may release it.
/// Adaptive mode with both signals adds the PSI and touch gates in `observe`
/// and skips the lagging 1-minute load average; the safe mode (and the
/// adaptive fallback) keeps `load1 < 1.5`.
fn release_allowed(rt: &Runtime, cfg: &DaemonConfig, active: &str, adaptive_ready: bool) -> bool {
    if !rt.screen_on {
        return false;
    }
    if matches!(active, "game" | "sleep") {
        return false;
    }
    if rt.env.thermal_global_mode == Some(1)
        || rt.env.thermal_perf_config.is_some_and(|v| v > 0)
        || rt
            .env
            .thermal_sconfig
            .is_some_and(crate::engine::thermal_scenario::is_yield)
    {
        return false;
    }
    if !matches!(
        rt.scenario,
        Scenario::Idle | Scenario::Browsing | Scenario::Lock
    ) {
        return false;
    }
    if let Some(fg) = rt.last_fg.as_deref() {
        if cfg.effective_app_map().get(fg).is_some_and(|p| p == "game") {
            return false;
        }
    }
    // With the live touch + PSI signals, the adaptive state machine gates the
    // release directly; the 1-minute load average would otherwise keep the
    // floor for up to a minute after a short burst. The safe mode (and the
    // adaptive fallback when a signal is missing) keeps the load guard.
    if adaptive_ready {
        return true;
    }
    !load1().is_some_and(|l| l >= 1.5)
}
