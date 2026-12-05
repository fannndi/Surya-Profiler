//! Runtime glue for the opt-in stale MIUI QoS release.

use super::{load1, write_release, Action, Observe};
use crate::daemon::observer::{self, Scenario};
use crate::daemon::{freq_audit, DaemonConfig, Runtime};
use std::time::Instant;

impl Runtime {
    pub(in crate::daemon) fn qos_release_tick(&mut self) {
        let cfg = self.config.get();
        if !cfg.qos_release || !cfg.enabled || self.restoring || !self.reconciled {
            return;
        }
        let now = Instant::now();
        if !self.qos_release.due(now) {
            return;
        }
        let Some(active) = self.active.clone() else {
            return;
        };
        let Some(desired) = freq_audit::desired_floors(&self.state_dir, &active) else {
            return;
        };
        let external = observer::read_floors().map(|f| (f.little_khz, f.big_khz));
        let allowed = release_allowed(self, cfg, &active);
        let action = self.qos_release.observe(
            Observe {
                external,
                desired: (desired.little_khz, desired.big_khz),
                allowed,
            },
            now,
        );
        if action != Action::Release {
            return;
        }
        let before = external
            .map(|(l, b)| format!("{l}/{b}"))
            .unwrap_or_else(|| "?".into());
        match write_release() {
            Ok(()) => {
                let after = observer::read_floors();
                let ok = after.is_some_and(|f| f.little_khz == 0 && f.big_khz == 0);
                self.qos_release.note_result(ok, now);
                if ok {
                    self.log(&format!(
                        "qos release: stale MIUI floor {before} kHz -> 0 (profile {active})"
                    ));
                } else {
                    self.log(
                        "qos release: write returned ok but msm_performance did not read zero; backing off",
                    );
                }
            }
            Err(e) => {
                self.qos_release.note_result(false, now);
                self.log(&format!("qos release failed: {e}"));
            }
        }
    }
}

/// Screen/profile/scenario/load guards. A mapped Game app or a camera/phone
/// scenario keeps MIUI's floor; only idle/browse-like use may release it.
fn release_allowed(rt: &Runtime, cfg: &DaemonConfig, active: &str) -> bool {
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
    // A busy device gets the boost it asked for; release only when idle.
    !load1().is_some_and(|l| l >= 1.5)
}
