//! `surya-prof trace qos`: attribute cpufreq floor writes from tracefs.
//!
//! The audit kernel has no kprobes/function tracer/debugfs, but tracefs is
//! mounted at `/sys/kernel/tracing` and exposes the static
//! `power:cpu_frequency_limits` tracepoint with `min_freq`, `max_freq`,
//! `cpu_id` and the writer's `common_pid`/comm. We create an isolated
//! `instances/surya-qos-<pid>` session, enable the event, snapshot `trace`,
//! parse it, and remove the instance. Nothing outside the instance is
//! written; the daemon never calls this on a timer.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Host tests point this at a fake tree; the device leaves it unset.
pub const TRACEFS_ROOT_ENV: &str = "SURYAPROFILER_TRACEFS_ROOT";
const LIMIT_EVENT: &str = "cpu_frequency_limits";
const LIMIT_ENABLE: &str = "events/power/cpu_frequency_limits/enable";
const FREQ_ENABLE: &str = "events/power/cpu_frequency/enable";
const LITTLE_FLOOR_KHZ: u32 = 576_000;
const BIG_FLOOR_KHZ: u32 = 652_800;
const MAX_EVENTS: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LimitEvent {
    pub ts_s: f64,
    pub comm: String,
    pub pid: i32,
    pub min_khz: u32,
    pub max_khz: u32,
    pub cpu_id: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WriterCount {
    pub comm: String,
    pub pid: i32,
    pub events: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QosTrace {
    pub source: String,
    pub seconds: u64,
    pub events: usize,
    pub transitions: usize,
    pub high_ms: u64,
    pub low_ms: u64,
    pub writers: Vec<WriterCount>,
    pub timeline: Vec<LimitEvent>,
}

/// Capture and parse one isolated tracefs session.
pub fn capture(seconds: u64) -> Result<QosTrace, String> {
    let mut inst = Instance::create(&tracefs_root())?;
    let text = inst.capture(seconds)?;
    drop(inst);
    let mut report = parse(&text, seconds);
    resolve_comms(&mut report);
    Ok(report)
}

/// tracefs prints `<...>` for some task headers (short-lived writers). The
/// PID is always present; resolve the live ones through `/proc/<pid>/comm`.
fn resolve_comms(report: &mut QosTrace) {
    for ev in &mut report.timeline {
        if ev.comm == "<...>" {
            if let Some(comm) = live_comm(ev.pid) {
                ev.comm = comm;
            }
        }
    }
    for writer in &mut report.writers {
        if writer.comm == "<...>" {
            if let Some(comm) = live_comm(writer.pid) {
                writer.comm = comm;
            }
        }
    }
}

fn live_comm(pid: i32) -> Option<String> {
    let comm = fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    let comm = comm.trim();
    (!comm.is_empty()).then(|| comm.to_string())
}

fn tracefs_root() -> PathBuf {
    std::env::var_os(TRACEFS_ROOT_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/sys/kernel/tracing"))
}

struct Instance {
    path: PathBuf,
}

impl Instance {
    fn create(root: &Path) -> Result<Self, String> {
        let base = root.join("instances");
        let path = base.join(format!("surya-qos-{}", std::process::id()));
        let _ = fs::remove_dir(&path);
        fs::create_dir_all(&path)
            .map_err(|e| format!("tracefs instance {}: {e}", path.display()))?;
        for rel in [LIMIT_ENABLE, FREQ_ENABLE] {
            let p = path.join(rel);
            if let Some(parent) = p.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::write(&p, "1").map_err(|e| format!("enable {}: {e}", p.display()))?;
        }
        let _ = fs::write(path.join("buffer_size_kb"), "4096");
        fs::write(path.join("tracing_on"), "1").map_err(|e| format!("tracing_on: {e}"))?;
        Ok(Self { path })
    }

    fn capture(&mut self, seconds: u64) -> Result<String, String> {
        if seconds > 0 {
            std::thread::sleep(Duration::from_secs(seconds));
        }
        let _ = fs::write(self.path.join("tracing_on"), "0");
        fs::read_to_string(self.path.join("trace")).map_err(|e| format!("read trace: {e}"))
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = fs::write(self.path.join("tracing_on"), "0");
        for rel in [LIMIT_ENABLE, FREQ_ENABLE] {
            let _ = fs::write(self.path.join(rel), "0");
        }
        let _ = fs::remove_dir(&self.path);
    }
}

/// Parse the `trace` snapshot. The pure part is unit-tested; `high_ms` and
/// `low_ms` cover the intervals between events on each policy (the interval
/// before the first event is unknown and is not guessed).
pub fn parse(text: &str, seconds: u64) -> QosTrace {
    let mut timeline: Vec<LimitEvent> = text.lines().filter_map(parse_limit_line).collect();
    let events = timeline.len();
    let mut writers: BTreeMap<(String, i32), usize> = BTreeMap::new();
    for ev in &timeline {
        *writers.entry((ev.comm.clone(), ev.pid)).or_insert(0) += 1;
    }
    let mut writers: Vec<WriterCount> = writers
        .into_iter()
        .map(|((comm, pid), events)| WriterCount { comm, pid, events })
        .collect();
    writers.sort_by(|a, b| b.events.cmp(&a.events).then(a.comm.cmp(&b.comm)));

    let mut by_cpu: BTreeMap<u32, Vec<&LimitEvent>> = BTreeMap::new();
    for ev in &timeline {
        by_cpu.entry(ev.cpu_id).or_default().push(ev);
    }
    let mut high_ms = 0u64;
    let mut low_ms = 0u64;
    let mut transitions = 0usize;
    for evs in by_cpu.values() {
        for w in evs.windows(2) {
            let dt = ((w[1].ts_s - w[0].ts_s).max(0.0) * 1000.0) as u64;
            if is_high(w[0]) {
                high_ms += dt;
            } else {
                low_ms += dt;
            }
            if is_high(w[0]) != is_high(w[1]) {
                transitions += 1;
            }
        }
    }
    if timeline.len() > MAX_EVENTS {
        timeline.truncate(MAX_EVENTS);
    }
    QosTrace {
        source: "tracefs:power/cpu_frequency_limits".into(),
        seconds,
        events,
        transitions,
        high_ms,
        low_ms,
        writers,
        timeline,
    }
}

fn is_high(ev: &LimitEvent) -> bool {
    let floor = if ev.cpu_id >= 6 {
        BIG_FLOOR_KHZ
    } else {
        LITTLE_FLOOR_KHZ
    };
    ev.min_khz > floor
}

fn parse_limit_line(line: &str) -> Option<LimitEvent> {
    let idx = line.find(LIMIT_EVENT)?;
    let mut before = line[..idx].trim_end();
    if let Some(stripped) = before.strip_suffix("power:") {
        before = stripped.trim_end();
    }
    let after = line[idx + LIMIT_EVENT.len()..].strip_prefix(':')?;
    let task_pid = before.split_whitespace().next()?;
    let (comm, pid) = task_pid.rsplit_once('-')?;
    let pid: i32 = pid.parse().ok()?;
    let ts_s: f64 = before
        .split_whitespace()
        .last()?
        .trim_end_matches(':')
        .parse()
        .ok()?;
    let mut min_khz = None;
    let mut max_khz = None;
    let mut cpu_id = None;
    for tok in after.split_whitespace() {
        if let Some(v) = tok.strip_prefix("min=") {
            min_khz = v.parse().ok();
        } else if let Some(v) = tok.strip_prefix("max=") {
            max_khz = v.parse().ok();
        } else if let Some(v) = tok.strip_prefix("cpu_id=") {
            cpu_id = v.parse().ok();
        }
    }
    Some(LimitEvent {
        ts_s,
        comm: comm.to_string(),
        pid,
        min_khz: min_khz?,
        max_khz: max_khz?,
        cpu_id: cpu_id?,
    })
}

#[cfg(test)]
mod tests;
