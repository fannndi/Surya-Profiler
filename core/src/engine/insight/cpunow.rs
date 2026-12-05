//! On-demand CPU-use sampler (read-only).
//!
//! Reads `/proc/<pid>/stat` + `/proc/<pid>/status` twice over a short window
//! and reports each process' share of one core. USER_HZ is 100 on Android,
//! so `delta_ticks / elapsed_seconds` is already percent-of-one-core.
//! Nothing is written; the call is only made while the user has the
//! Diagnostics screen open.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

/// Most rows carried to the app.
pub const MAX_ROWS: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct CpuRow {
    pub pid: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<u32>,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pkg: Option<String>,
    /// Share of one core (100 = one full core).
    pub cpu_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct CpuNowSnapshot {
    pub elapsed_ms: u64,
    pub rows: Vec<CpuRow>,
}

/// Samples every process over `duration` (normally 2 s). A missing `/proc`
/// yields an empty snapshot instead of an error.
pub fn sample(
    proc_root: &Path,
    duration: Duration,
    package_map: &BTreeMap<u32, String>,
) -> CpuNowSnapshot {
    let start = Instant::now();
    let before = snapshot_ticks(proc_root);
    let now = Instant::now();
    let wait = duration.saturating_sub(now.duration_since(start));
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
    let elapsed = start.elapsed();
    let after = snapshot_ticks(proc_root);
    let secs = elapsed.as_secs_f64().max(0.05);
    let mut rows = Vec::new();
    for (pid, ticks) in &after {
        let Some(old) = before.get(pid) else {
            continue;
        };
        let delta = ticks.saturating_sub(*old);
        if delta == 0 {
            continue;
        }
        let (name, uid) = process_meta(proc_root, *pid);
        let pkg = uid.and_then(|u| package_map.get(&u).cloned());
        rows.push(CpuRow {
            pid: *pid,
            uid,
            name: pkg.clone().unwrap_or(name),
            pkg,
            cpu_pct: (delta as f64 / secs * 10.0).round() / 10.0,
        });
    }
    rows.sort_by(|a, b| b.cpu_pct.total_cmp(&a.cpu_pct).then(a.pid.cmp(&b.pid)));
    rows.truncate(MAX_ROWS);
    CpuNowSnapshot {
        elapsed_ms: elapsed.as_millis() as u64,
        rows,
    }
}

fn snapshot_ticks(proc_root: &Path) -> BTreeMap<u32, u64> {
    let mut out = BTreeMap::new();
    let Ok(entries) = fs::read_dir(proc_root) else {
        return out;
    };
    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if let Some(ticks) = process_ticks(proc_root, pid) {
            out.insert(pid, ticks);
        }
    }
    out
}

fn process_ticks(proc_root: &Path, pid: u32) -> Option<u64> {
    let raw = fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok()?;
    // comm can contain spaces/parentheses: take the LAST ')'.
    let close = raw.rfind(')')?;
    let rest = raw.get(close + 1..)?.trim_start();
    let fields: Vec<&str> = rest.split_whitespace().collect();
    let utime: u64 = fields.get(11)?.parse().ok()?;
    let stime: u64 = fields.get(12)?.parse().ok()?;
    Some(utime.saturating_add(stime))
}

fn process_meta(proc_root: &Path, pid: u32) -> (String, Option<u32>) {
    let raw = fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).unwrap_or_default();
    let name = raw
        .find('(')
        .and_then(|open| raw.rfind(')').map(|close| &raw[open + 1..close]))
        .unwrap_or("?")
        .to_string();
    let uid = fs::read_to_string(proc_root.join(pid.to_string()).join("status"))
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|line| line.strip_prefix("Uid:"))
                .and_then(|rest| rest.split_whitespace().next())
                .and_then(|v| v.parse().ok())
        });
    (name, uid)
}

/// Parses `cmd package list packages -U` output:
/// `package:com.foo uid:10123`.
pub fn parse_package_map(text: &str) -> BTreeMap<u32, String> {
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("package:") else {
            continue;
        };
        let mut parts = rest.split_whitespace();
        let Some(pkg) = parts.next() else {
            continue;
        };
        let Some(uid) = parts
            .find_map(|p| p.strip_prefix("uid:"))
            .and_then(|v| v.parse::<u32>().ok())
        else {
            continue;
        };
        // Work-profile uids share the app id; keep the first (user 0 wins
        // because `cmd package` prints it first).
        out.entry(uid).or_insert_with(|| pkg.to_string());
    }
    out
}
