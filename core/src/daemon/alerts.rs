//! Threshold alerts owned by the daemon (temperature / screen-off drain).
//!
//! The daemon decides when an alert is due; the app only posts the
//! notification. All values are read-only telemetry — this module never
//! writes a device node or a setting.

use crate::daemon::config::DaemonConfig;
use crate::engine::env::EnvSnapshot;

/// One alert to emit on the wire.
#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub kind: String,
    pub title: String,
    pub body: String,
    pub notify: bool,
}

/// Pure alert state. Host tests drive it with explicit `Instant`s.
#[derive(Debug, Default)]
pub struct AlertState {
    temp_warned: bool,
    off: Option<OffPeriod>,
}

#[derive(Debug, Clone, Copy)]
struct OffPeriod {
    /// Epoch milliseconds. `Instant` excludes suspend time, which made an
    /// overnight screen-off period look shorter than 30 minutes (no report)
    /// or inflated the %/h rate by the suspend ratio.
    at: u64,
    pct: Option<u8>,
}

impl AlertState {
    /// Temperature crossing. Returns one alert on a crossing, and one
    /// non-notifying "cooled" line when the warning clears.
    pub fn on_env(&mut self, env: &EnvSnapshot, cfg: &DaemonConfig) -> Option<Alert> {
        if !cfg.temp_warn {
            self.temp_warned = false;
            return None;
        }
        let temp = env.battery_temp_c?;
        let limit = cfg.temp_warn_c.clamp(30.0, 60.0);
        if !self.temp_warned && temp >= limit {
            self.temp_warned = true;
            return Some(Alert {
                kind: "temp".into(),
                title: format!("Battery at {temp:.1} °C"),
                body: format!(
                    "Battery temperature reached {temp:.1} °C (warning at {limit:.0} °C). \
                     Stop gaming or charging for a while."
                ),
                notify: true,
            });
        }
        if self.temp_warned && temp <= limit - 3.0 {
            self.temp_warned = false;
            return Some(Alert {
                kind: "temp".into(),
                title: format!("Battery cooled to {temp:.1} °C"),
                body: "The temperature warning cleared after a 3 °C drop.".into(),
                notify: false,
            });
        }
        None
    }

    /// Screen transition. On screen-off the start point is recorded; on
    /// screen-on a period of 30 min or more produces a drain report and, when
    /// high, a notification.
    pub fn on_screen(
        &mut self,
        now_ms: u64,
        on: bool,
        pct: Option<u8>,
        charging: Option<bool>,
        cfg: &DaemonConfig,
    ) -> Option<Alert> {
        if on {
            let period = self.off.take()?;
            if !cfg.drain_alert || charging == Some(true) {
                return None;
            }
            let minutes = now_ms.saturating_sub(period.at) / 60_000;
            if minutes < 30 {
                return None;
            }
            let (Some(start), Some(end)) = (period.pct, pct) else {
                return None;
            };
            let pct_lost = start.saturating_sub(end);
            let hours = minutes as f32 / 60.0;
            let rate = pct_lost as f32 / hours.max(0.01);
            let high = minutes >= 60 && pct_lost >= 2 && rate >= cfg.drain_alert_rate.max(0.1);
            return Some(Alert {
                kind: "drain".into(),
                title: format!("Screen-off drain {rate:.1}%/h"),
                body: format!(
                    "{minutes} min off: {start}% to {end}% ({pct_lost}% lost).{}",
                    if high {
                        " This is above your alert rate."
                    } else {
                        ""
                    }
                ),
                notify: high,
            });
        }
        self.off = if cfg.drain_alert && charging != Some(true) {
            Some(OffPeriod { at: now_ms, pct })
        } else {
            None
        };
        None
    }
}

#[cfg(test)]
mod tests;
