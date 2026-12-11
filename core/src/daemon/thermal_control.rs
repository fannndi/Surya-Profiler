//! Thermal anticipation for the Game profile (closed-loop cap modulation).
//!
//! MIUI's thermal engine trips late and recovers with hysteresis, so a hot
//! gaming session oscillates between full clocks and hard mitigation. This
//! module instead watches the battery temperature and steps the big-cluster
//! cap down a couple of OPPs *before* the trip, stepping back up as it
//! cools: less heat, no trip oscillation, and more sustained performance
//! than post-trip clamping delivers.
//!
//! Bounds make it safe: it only runs while the Game profile is active and
//! the screen is on, never moves the cap more than [`MAX_STEPS`] OPPs
//! below the profile value, restores the profile value when the temperature
//! signal is missing or the profile/screen changes, and every write goes
//! through the normal plan (max ≥ floor, verify, `written` ownership). The
//! floor audit only watches `scaling_min_freq`, so the modulation never
//! fights it; a profile switch re-applies the new pack through the same
//! ownership rules.

use std::time::{Duration, Instant};

/// Engage at this battery temperature (°C). surya trips the game thermal
/// config well above this; 42 °C battery ≈ skin near the trip band.
pub const ENGAGE_C: f32 = 42.0;
/// Recover fully below this temperature (°C).
pub const RECOVER_C: f32 = 40.0;
/// Two consecutive hot samples before engaging (breaks transient spikes).
/// The glue tunes it with `SURYAPROFILER_THERMAL_DEBOUNCE_MS`; tests pass
/// the same value explicitly.
pub const HOT_DEBOUNCE: Duration = Duration::from_secs(20);
/// Never more than two OPP steps below the profile cap (≈ −6 % big clock).
pub const MAX_STEPS: u8 = 2;

/// One decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    /// Keep/raise the modulation: the caller applies `steps` OPPs below
    /// the profile cap.
    Step(u8),
    /// Drop one step (cooler).
    Unstep(u8),
    /// Restore the profile cap (disengaged).
    Restore,
}

pub struct ThermalControl {
    engaged: bool,
    steps: u8,
    hot_since: Option<Instant>,
    last_change: Option<Instant>,
}

impl ThermalControl {
    pub fn new() -> Self {
        ThermalControl {
            engaged: false,
            steps: 0,
            hot_since: None,
            last_change: None,
        }
    }

    #[cfg(test)]
    pub fn steps(&self) -> u8 {
        self.steps
    }

    /// Feed one observation. `temp_c` is read directly from the battery
    /// node (3 s cadence), `allowed` = the Game-profile guards from the
    /// main loop. Timing envs (step/recover intervals) live in the glue;
    /// the machine handles the threshold logic and the one-timer pacing.
    pub fn observe(
        &mut self,
        temp_c: Option<f32>,
        allowed: bool,
        debounce: Duration,
        step_hold: Duration,
        recover_hold: Duration,
        now: Instant,
    ) -> Action {
        if !allowed {
            if self.engaged {
                self.reset();
                return Action::Restore;
            }
            return Action::None;
        }
        let Some(t) = temp_c else {
            // A missing temperature signal must not leave the cap lowered.
            if self.engaged {
                self.reset();
                return Action::Restore;
            }
            return Action::None;
        };
        let paced = |last: &mut Option<Instant>, hold: Duration| -> bool {
            match *last {
                Some(t) if now.duration_since(t) < hold => false,
                _ => {
                    *last = Some(now);
                    true
                }
            }
        };
        if !self.engaged {
            if t >= ENGAGE_C {
                let since = *self.hot_since.get_or_insert(now);
                if now.duration_since(since) >= debounce && paced(&mut self.last_change, step_hold)
                {
                    self.engaged = true;
                    self.steps = 1;
                    return Action::Step(1);
                }
            } else {
                self.hot_since = None;
            }
            return Action::None;
        }
        if t >= ENGAGE_C {
            if self.steps < MAX_STEPS && paced(&mut self.last_change, step_hold) {
                self.steps += 1;
                return Action::Step(self.steps);
            }
            return Action::None;
        }
        if t <= RECOVER_C {
            if paced(&mut self.last_change, recover_hold) {
                self.steps -= 1;
                if self.steps == 0 {
                    self.reset();
                    return Action::Restore;
                }
                return Action::Unstep(self.steps);
            }
            return Action::None;
        }
        // Between the thresholds: hold the current step.
        Action::None
    }

    fn reset(&mut self) {
        self.engaged = false;
        self.steps = 0;
        self.hot_since = None;
        self.last_change = None;
    }
}

impl Default for ThermalControl {
    fn default() -> Self {
        Self::new()
    }
}

/// Maps a profile cap + step count onto the policy OPP table (descending).
/// `None` when the cap is not on the table or the modulation is a no-op.
pub fn target_cap(profile_cap_khz: u32, steps: u8, table_desc: &[u32]) -> Option<u32> {
    let idx = table_desc.iter().position(|f| *f == profile_cap_khz)?;
    let idx = (idx + steps as usize).min(table_desc.len() - 1);
    let target = table_desc[idx];
    (target != profile_cap_khz).then_some(target)
}

mod runtime;

#[cfg(test)]
mod tests;
