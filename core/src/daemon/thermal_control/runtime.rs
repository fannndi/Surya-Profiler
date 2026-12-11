//! Runtime glue for thermal anticipation (impl [`Runtime`](super::super::Runtime)).
//!
//! The state machine runs on the 3 s supervisor tick; the temperature is
//! read straight from the battery node (the 30 s env sample is far too
//! coarse for a pre-trip controller). A step change re-applies the active
//! pack through the normal plan with `big_cap_override`, so ownership,
//! verify and the floor rules all stay in one place.

use super::super::Store;
use super::{target_cap, Action};
use crate::daemon::Runtime;
use crate::engine::env::parse_temp_tenths;
use crate::engine::probe;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

impl Runtime {
    /// Called from `supervise` every tick.
    pub(in crate::daemon) fn thermal_tick(&mut self) {
        let cfg = self.config.get();
        let allowed = cfg.thermal_anticipation
            && cfg.enabled
            && !self.restoring
            && self.reconciled
            && self.active.as_deref() == Some("game")
            && self.screen_on
            && !self.locked;
        let now = Instant::now();
        let temp = read_battery_temp_c();
        let action =
            self.thermal
                .observe(temp, allowed, debounce(), step_hold(), recover_hold(), now);
        let mut changed = false;
        match action {
            Action::Step(steps) | Action::Unstep(steps) => {
                if let Some(cap) = self.modulated_cap(steps) {
                    if self.mod_cap.swap(cap, Ordering::Relaxed) != cap {
                        self.log(&format!(
                            "thermal: game big cap modulated to {cap} kHz ({steps} step(s) below the profile, battery {} °C)",
                            temp.map(|t| format!("{t:.1}")).unwrap_or_else(|| "?".into()),
                        ));
                        changed = true;
                    }
                }
            }
            Action::Restore => {
                if self.mod_cap.swap(0, Ordering::Relaxed) != 0 {
                    self.log("thermal: modulation released — back at the profile cap");
                    changed = true;
                }
            }
            Action::None => {}
        }
        if changed {
            self.evaluate("thermal_mod", None);
        }
    }

    /// `steps` OPPs below the Game profile's big cap, from the live OPP
    /// table (device-verified values only; anything else is a no-op).
    fn modulated_cap(&self, steps: u8) -> Option<u32> {
        let profiles = Store::new(&self.state_dir).load_profiles(None).ok()?;
        let p = profiles.profiles.iter().find(|p| p.id == "game")?;
        let cap: u32 = p
            .params
            .get("policy6.scaling_max_freq")?
            .trim()
            .parse()
            .ok()?;
        let raw =
            probe::read("sys/devices/system/cpu/cpufreq/policy6/scaling_available_frequencies")?;
        let mut table: Vec<u32> = raw
            .split_whitespace()
            .filter_map(|t| t.parse().ok())
            .collect();
        table.sort_unstable_by(|a, b| b.cmp(a));
        target_cap(cap, steps, &table)
    }
}

/// Direct battery-temperature read (tenths → °C); `None` when the node is
/// absent (host fakes without it simply never modulate).
fn read_battery_temp_c() -> Option<f32> {
    let raw = probe::read("sys/class/power_supply/battery/temp")?;
    parse_temp_tenths(&raw)
}

fn env_dur(name: &str, default_ms: u64, min_ms: u64) -> Duration {
    let ms = std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default_ms)
        .max(min_ms);
    Duration::from_millis(ms)
}

fn debounce() -> Duration {
    env_dur(
        "SURYAPROFILER_THERMAL_DEBOUNCE_MS",
        super::HOT_DEBOUNCE.as_millis() as u64,
        2_000,
    )
}
fn step_hold() -> Duration {
    env_dur("SURYAPROFILER_THERMAL_STEP_MS", 15_000, 5_000)
}

fn recover_hold() -> Duration {
    env_dur("SURYAPROFILER_THERMAL_RECOVER_MS", 30_000, 10_000)
}
