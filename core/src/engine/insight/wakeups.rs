//! Kernel wakeup-source telemetry (read-only).
//!
//! Reads `/sys/class/wakeup/wakeup*/{name,active_count,wakeup_count,
//! total_time_ms,prevent_suspend_time_ms}` and aggregates sources with the
//! same name. The daemon owns the "mark" baseline; this module only parses
//! one snapshot so it stays pure and host-testable.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Most rows the wire snapshot carries (the UI shows fewer).
pub const MAX_ROWS: usize = 40;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct WakeupRow {
    pub name: String,
    pub awake_ms: u64,
    pub active: u64,
    pub wakeups: u64,
    pub prevent_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct WakeupSnapshot {
    /// `wakeup` when the kernel exposes counters, else `none`.
    pub source: String,
    /// `boot` or `mark` (the daemon rewrites this after diffing).
    #[serde(default)]
    pub base: String,
    /// Seconds represented by this snapshot (boot uptime or mark age).
    #[serde(default)]
    pub age_s: u64,
    /// CPU-awake time in the represented window, when `/proc/timer_list` is
    /// readable. `None` means "unknown", never zero-by-default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub awake_ms: Option<u64>,
    pub rows: Vec<WakeupRow>,
}

/// Default sysfs location under the configured root.
pub fn root() -> PathBuf {
    crate::engine::env::default_root().join("sys/class/wakeup")
}

/// Reads one cumulative snapshot. Missing nodes yield an empty `none` source.
pub fn read(root: &Path) -> WakeupSnapshot {
    let Ok(entries) = fs::read_dir(root) else {
        return WakeupSnapshot {
            source: "none".into(),
            ..WakeupSnapshot::default()
        };
    };
    let mut by_name: BTreeMap<String, WakeupRow> = BTreeMap::new();
    for entry in entries.flatten() {
        let dir = entry.path();
        let Some(name) = dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with("wakeup") || name == "wakeup" {
            continue;
        }
        let Some(source_name) = read_trim(&dir.join("name")) else {
            continue;
        };
        if source_name.is_empty() {
            continue;
        }
        let row = by_name
            .entry(source_name.clone())
            .or_insert_with(|| WakeupRow {
                name: source_name,
                ..WakeupRow::default()
            });
        row.awake_ms = row
            .awake_ms
            .saturating_add(read_u64(&dir.join("total_time_ms")).unwrap_or(0));
        row.active = row
            .active
            .saturating_add(read_u64(&dir.join("active_count")).unwrap_or(0));
        row.wakeups = row
            .wakeups
            .saturating_add(read_u64(&dir.join("wakeup_count")).unwrap_or(0));
        row.prevent_ms = row
            .prevent_ms
            .saturating_add(read_u64(&dir.join("prevent_suspend_time_ms")).unwrap_or(0));
    }
    let mut rows: Vec<WakeupRow> = by_name.into_values().collect();
    rows.sort_by(|a, b| {
        b.awake_ms
            .cmp(&a.awake_ms)
            .then(b.wakeups.cmp(&a.wakeups))
            .then(a.name.cmp(&b.name))
    });
    rows.truncate(MAX_ROWS);
    WakeupSnapshot {
        source: if rows.is_empty() {
            "none".into()
        } else {
            "wakeup".into()
        },
        base: "boot".into(),
        age_s: 0,
        awake_ms: None,
        rows,
    }
}

/// Boot identity for the mark (a mark from an earlier boot is invalid).
pub fn boot_id(proc_root: &Path) -> Option<String> {
    read_trim(&proc_root.join("sys/kernel/random/boot_id"))
        .map(|s| s.replace([' ', '\n', '\r', '\t'], ""))
        .filter(|s| !s.is_empty())
}

/// Uptime in whole seconds (monotonic; does not advance in deep sleep).
pub fn uptime_s(proc_root: &Path) -> Option<u64> {
    let raw = read_trim(&proc_root.join("uptime"))?;
    raw.split_whitespace()
        .next()?
        .parse::<f64>()
        .ok()
        .map(|v| v as u64)
}

/// CPU-awake milliseconds from `/proc/timer_list` (`now at N nsecs`), when
/// readable. The monotonic clock stops in deep sleep, so this is awake time.
pub fn awake_ms(proc_root: &Path) -> Option<u64> {
    let raw = read_trim(&proc_root.join("timer_list"))?;
    for line in raw.lines() {
        let Some(rest) = line.strip_prefix("now at ") else {
            continue;
        };
        let nsecs: u64 = rest.split_whitespace().next()?.parse().ok()?;
        return Some(nsecs / 1_000_000);
    }
    None
}

/// Subtracts a mark from a fresh cumulative snapshot. Counters can go
/// backwards when a source disappears; saturate at zero.
pub fn diff(current: &WakeupSnapshot, mark: &WakeupSnapshot) -> WakeupSnapshot {
    let base: BTreeMap<&str, &WakeupRow> = mark.rows.iter().map(|r| (r.name.as_str(), r)).collect();
    let mut rows: Vec<WakeupRow> = current
        .rows
        .iter()
        .map(|cur| {
            let old = base.get(cur.name.as_str());
            WakeupRow {
                name: cur.name.clone(),
                awake_ms: cur
                    .awake_ms
                    .saturating_sub(old.map(|r| r.awake_ms).unwrap_or(0)),
                active: cur
                    .active
                    .saturating_sub(old.map(|r| r.active).unwrap_or(0)),
                wakeups: cur
                    .wakeups
                    .saturating_sub(old.map(|r| r.wakeups).unwrap_or(0)),
                prevent_ms: cur
                    .prevent_ms
                    .saturating_sub(old.map(|r| r.prevent_ms).unwrap_or(0)),
            }
        })
        .filter(|r| r.awake_ms > 0 || r.active > 0 || r.wakeups > 0 || r.prevent_ms > 0)
        .collect();
    rows.sort_by(|a, b| {
        b.awake_ms
            .cmp(&a.awake_ms)
            .then(b.wakeups.cmp(&a.wakeups))
            .then(a.name.cmp(&b.name))
    });
    rows.truncate(MAX_ROWS);
    WakeupSnapshot {
        source: current.source.clone(),
        base: "mark".into(),
        age_s: current.age_s,
        awake_ms: match (current.awake_ms, mark.awake_ms) {
            (Some(now), Some(before)) => Some(now.saturating_sub(before)),
            _ => current.awake_ms,
        },
        rows,
    }
}

fn read_trim(path: &Path) -> Option<String> {
    fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn read_u64(path: &Path) -> Option<u64> {
    read_trim(path)?.parse().ok()
}
