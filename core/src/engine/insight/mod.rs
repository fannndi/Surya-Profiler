//! Read-only battery/heat intelligence.
//!
//! This module only reads: kernel wakeup counters, `dumpsys batterystats`,
//! `/proc` CPU ticks and `dumpsys battery`. The daemon owns the on-demand
//! cadence, the "mark" baseline and the wire events. Nothing here writes a
//! device node or a framework setting.

pub mod battery;
pub mod batterystats;
pub mod cpufreq;
pub mod cpunow;
pub mod uid;
pub mod wakeups;

pub use battery::BatteryHealthSnapshot;
pub use batterystats::{DrainRow, TopDrainSnapshot};
pub use cpufreq::{CpufreqSnapshot, FreqState, PolicyResidency};
pub use cpunow::{CpuNowSnapshot, CpuRow};
pub use uid::{UidResidency, UidSnapshot};
pub use wakeups::{WakeupRow, WakeupSnapshot};

#[cfg(test)]
mod tests;
