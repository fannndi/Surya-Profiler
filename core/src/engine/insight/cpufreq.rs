//! Read-only CPU frequency residency (`time_in_state`).
//!
//! Answers the one question a live `scaling_cur_freq` cannot: where did the
//! CPU actually spend its time? The counters are cumulative since boot, so
//! this is an on-demand diagnostic, never a timer. No node is written.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// One `time_in_state` row (share of the policy's total ticks).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FreqState {
    pub khz: u32,
    pub ticks: u64,
    pub pct: f64,
}

/// Residency for one cpufreq policy (a cluster on surya).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PolicyResidency {
    pub policy: String,
    /// Lowest OPP advertised by the driver (`cpuinfo_min_freq`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lowest_khz: Option<u32>,
    /// Live policy floor (`scaling_min_freq`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live_min_khz: Option<u32>,
    /// Live selected frequency at read time (`scaling_cur_freq`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_khz: Option<u32>,
    /// Share of time spent exactly at `live_min_khz`.
    pub at_floor_pct: f64,
    pub total_ticks: u64,
    pub states: Vec<FreqState>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CpufreqSnapshot {
    pub little: PolicyResidency,
    pub big: PolicyResidency,
}

/// Reads both policies under `root` (the real `/` or a test fixture).
pub fn read(root: &Path) -> CpufreqSnapshot {
    CpufreqSnapshot {
        little: policy(root, "policy0"),
        big: policy(root, "policy6"),
    }
}

fn policy(root: &Path, name: &str) -> PolicyResidency {
    let base = root.join("sys/devices/system/cpu/cpufreq").join(name);
    policy_at(name, &base)
}

fn policy_at(name: &str, base: &Path) -> PolicyResidency {
    let states = read_states(&base.join("stats/time_in_state"));
    let total: u64 = states.iter().map(|s| s.ticks).sum();
    let live_min = read_u32(&base.join("scaling_min_freq"));
    let at_floor_pct = live_min
        .and_then(|khz| states.iter().find(|s| s.khz == khz))
        .map(|s| pct(s.ticks, total))
        .unwrap_or(0.0);
    PolicyResidency {
        policy: name.to_string(),
        lowest_khz: read_u32(&base.join("cpuinfo_min_freq")),
        live_min_khz: live_min,
        current_khz: read_u32(&base.join("scaling_cur_freq")),
        at_floor_pct,
        total_ticks: total,
        states,
    }
}

fn read_states(path: &Path) -> Vec<FreqState> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for line in raw.lines() {
        let mut it = line.split_whitespace();
        let (Some(khz), Some(ticks)) = (it.next(), it.next()) else {
            continue;
        };
        let (Ok(khz), Ok(ticks)) = (khz.parse::<u32>(), ticks.parse::<u64>()) else {
            continue;
        };
        rows.push((khz, ticks));
    }
    rows.sort_by_key(|(khz, _)| *khz);
    let total: u64 = rows.iter().map(|(_, ticks)| *ticks).sum();
    rows.into_iter()
        .map(|(khz, ticks)| FreqState {
            khz,
            ticks,
            pct: pct(ticks, total),
        })
        .collect()
}

fn pct(ticks: u64, total: u64) -> f64 {
    if total == 0 {
        return 0.0;
    }
    ((ticks as f64) * 1000.0 / (total as f64)).round() / 10.0
}

fn read_u32(path: &PathBuf) -> Option<u32> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse().ok())
}
