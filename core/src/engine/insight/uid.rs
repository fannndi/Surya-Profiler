//! Per-UID CPU frequency residency (`/proc/uid_time_in_state`).
//!
//! The kernel's `cpufreq_times` accounting exposes, for every UID, how many
//! ticks it spent at each policy frequency (little cluster first, big
//! cluster second). This answers "which app keeps the little cluster high?"
//! without guessing from instantaneous `scaling_cur_freq` samples.
//!
//! Read-only: the file is opened once on demand; nothing is written.

use super::cpufreq::FreqState;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// One UID's frequency split across both policies.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UidResidency {
    pub uid: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    pub total_ticks: u64,
    pub little_ticks: u64,
    pub big_ticks: u64,
    /// Most-used frequency (kHz) and its share of the UID's total.
    pub top_khz: u32,
    pub top_pct: f64,
    /// Per-frequency rows; `pct` is the share within this cluster.
    pub little: Vec<FreqState>,
    pub big: Vec<FreqState>,
}

/// Whole `uid_time_in_state` snapshot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct UidSnapshot {
    pub source: String,
    pub little_freqs: Vec<u32>,
    pub big_freqs: Vec<u32>,
    pub rows: Vec<UidResidency>,
}

/// Most UID rows carried to the CLI/app.
pub const MAX_ROWS: usize = 30;

/// Reads and sorts `/proc/uid_time_in_state` (descending total ticks).
pub fn read(root: &Path) -> UidSnapshot {
    let little = read_freqs(root, "policy0");
    let big = read_freqs(root, "policy6");
    let text = fs::read_to_string(root.join("proc/uid_time_in_state")).unwrap_or_default();
    let mut rows = parse(&text, &little, &big);
    rows.sort_by(|a, b| b.total_ticks.cmp(&a.total_ticks).then(a.uid.cmp(&b.uid)));
    UidSnapshot {
        source: "/proc/uid_time_in_state".into(),
        little_freqs: little,
        big_freqs: big,
        rows,
    }
}

/// Pure parser. The header is `uid: <freq>...`; every row is
/// `<uid>: <ticks>...`. The policy lists split the columns; when they do not
/// match, the second `300000` (the big cluster's first OPP) is the boundary.
pub fn parse(text: &str, little_freqs: &[u32], big_freqs: &[u32]) -> Vec<UidResidency> {
    let mut lines = text.lines();
    let Some(header) = lines.next() else {
        return Vec::new();
    };
    let freqs: Vec<u32> = header
        .split_whitespace()
        .skip(1)
        .filter_map(|t| t.parse().ok())
        .collect();
    if freqs.is_empty() {
        return Vec::new();
    }
    let split = split_at(&freqs, little_freqs, big_freqs);
    let little_cols = &freqs[..split];
    let big_cols = &freqs[split..];
    let mut rows = Vec::new();
    for line in lines {
        let mut it = line.split_whitespace();
        let Some(uid_raw) = it.next() else { continue };
        let Some(uid) = uid_raw.trim_end_matches(':').parse::<u32>().ok() else {
            continue;
        };
        let values: Vec<u64> = it.filter_map(|t| t.parse().ok()).collect();
        let little = states(little_cols, &values);
        let big = states(big_cols, &values[little_cols.len().min(values.len())..]);
        let little_ticks: u64 = little.iter().map(|s| s.ticks).sum();
        let big_ticks: u64 = big.iter().map(|s| s.ticks).sum();
        let total = little_ticks + big_ticks;
        let (top_khz, top_pct) = top(&little, &big, total);
        rows.push(UidResidency {
            uid,
            package: None,
            total_ticks: total,
            little_ticks,
            big_ticks,
            top_khz,
            top_pct,
            little,
            big,
        });
    }
    rows
}

fn split_at(freqs: &[u32], little: &[u32], big: &[u32]) -> usize {
    if !little.is_empty() && !big.is_empty() && freqs.len() == little.len() + big.len() {
        return little.len();
    }
    // uid_time_in_state concatenates both policy tables; the big cluster
    // starts at the second 300000 (the shared lowest OPP).
    freqs
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, khz)| **khz == 300_000)
        .map(|(i, _)| i)
        .unwrap_or(freqs.len())
}

fn states(freqs: &[u32], values: &[u64]) -> Vec<FreqState> {
    let ticks = |i: usize| values.get(i).copied().unwrap_or(0);
    let total: u64 = (0..freqs.len()).map(ticks).sum();
    freqs
        .iter()
        .enumerate()
        .map(|(i, khz)| FreqState {
            khz: *khz,
            ticks: ticks(i),
            pct: pct(ticks(i), total),
        })
        .collect()
}

fn top(little: &[FreqState], big: &[FreqState], total: u64) -> (u32, f64) {
    little
        .iter()
        .chain(big)
        .max_by_key(|s| s.ticks)
        .map(|s| (s.khz, pct(s.ticks, total)))
        .unwrap_or((0, 0.0))
}

fn pct(ticks: u64, total: u64) -> f64 {
    if total == 0 {
        return 0.0;
    }
    ((ticks as f64) * 1000.0 / (total as f64)).round() / 10.0
}

fn read_freqs(root: &Path, policy: &str) -> Vec<u32> {
    fs::read_to_string(root.join(format!(
        "sys/devices/system/cpu/cpufreq/{policy}/scaling_available_frequencies"
    )))
    .ok()
    .map(|s| {
        s.split_whitespace()
            .filter_map(|t| t.parse().ok())
            .collect()
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests;
