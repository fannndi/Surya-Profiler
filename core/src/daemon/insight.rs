//! On-demand read-only insight jobs (wakeups, top drain, CPU now, battery).
//!
//! Every job runs on its own short-lived thread: `dumpsys` and a 2 s `/proc`
//! sample must never block the 3 s decision loop. Results travel back as one
//! `Msg::Insight` and are emitted by the main loop. The only file this module
//! writes is the user-requested wakeup "mark" baseline under the state dir.

use crate::engine::env::default_root;
use crate::engine::insight::{
    battery, batterystats, cpufreq, cpunow, uid, BatteryHealthSnapshot, CpuNowSnapshot,
    CpufreqSnapshot, TopDrainSnapshot, UidSnapshot, WakeupSnapshot,
};
use crate::platform;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

use super::{Event, Runtime};

const WAKEUPS_MARK: &str = "wakeups-mark.json";
const DUMPSYS_TIMEOUT: Duration = Duration::from_secs(25);
const CMD_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum InsightPayload {
    Wakeups(WakeupSnapshot),
    TopDrain(TopDrainSnapshot),
    CpuNow(CpuNowSnapshot),
    Cpufreq(CpufreqSnapshot),
    Uid(UidSnapshot),
    Battery(BatteryHealthSnapshot),
    Report(super::power::report::PowerReport),
    Error { kind: String, message: String },
}

#[derive(Debug, Serialize, Deserialize)]
struct WakeupMark {
    boot_id: Option<String>,
    uptime_s: u64,
    awake_ms: Option<u64>,
    rows: Vec<crate::engine::insight::WakeupRow>,
}

/// One-shot CLI variant (`surya-prof insight <kind>`): same parsers, JSON out.
pub fn cli(kind: &str, mark: bool, state_dir: &Path) -> serde_json::Value {
    match run(kind, mark, state_dir) {
        InsightPayload::Wakeups(v) => serde_json::to_value(v),
        InsightPayload::TopDrain(v) => serde_json::to_value(v),
        InsightPayload::CpuNow(v) => serde_json::to_value(v),
        InsightPayload::Cpufreq(v) => serde_json::to_value(v),
        InsightPayload::Uid(v) => serde_json::to_value(v),
        InsightPayload::Battery(v) => serde_json::to_value(v),
        InsightPayload::Report(v) => serde_json::to_value(v),
        InsightPayload::Error { kind, message } => Ok(serde_json::json!({
            "error": message,
            "kind": kind,
        })),
    }
    .unwrap_or_else(|e| serde_json::json!({ "error": e.to_string() }))
}

/// At most four on-demand insight jobs in flight (Diagnostics opens four at
/// once; repeated taps must not spawn unbounded 25 s dumpsys processes).
static IN_FLIGHT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// Starts one job. Unknown kinds return an `Error` payload.
pub(super) fn spawn(kind: String, mark: bool, state_dir: PathBuf, tx: Sender<super::Msg>) {
    use std::sync::atomic::Ordering;
    if IN_FLIGHT.fetch_add(1, Ordering::AcqRel) >= 4 {
        IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
        let _ = tx.send(super::Msg::Insight(Box::new(InsightPayload::Error {
            kind,
            message: "too many insight jobs in flight; retry shortly".into(),
        })));
        return;
    }
    let spawn = std::thread::Builder::new()
        .name(format!("insight-{kind}"))
        .spawn(move || {
            let payload = run(&kind, mark, &state_dir);
            IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
            let _ = tx.send(super::Msg::Insight(Box::new(payload)));
        });
    if spawn.is_err() {
        IN_FLIGHT.fetch_sub(1, Ordering::AcqRel);
    }
}

fn run(kind: &str, mark: bool, state_dir: &Path) -> InsightPayload {
    match kind {
        "wakeups" => InsightPayload::Wakeups(wakeups(mark, state_dir)),
        "topdrain" => InsightPayload::TopDrain(top_drain()),
        "cpunow" => InsightPayload::CpuNow(cpu_now()),
        "cpufreq" => InsightPayload::Cpufreq(cpufreq::read(&default_root())),
        "uid" => InsightPayload::Uid(uid_residency()),
        "battery" => match dumpsys(&["battery"]) {
            Some(text) => InsightPayload::Battery(battery::parse(&text)),
            None => InsightPayload::Error {
                kind: kind.into(),
                message: "dumpsys battery produced no output".into(),
            },
        },
        "report" => InsightPayload::Report(super::power::report::build_from_store(state_dir)),
        other => InsightPayload::Error {
            kind: other.into(),
            message: format!("unknown insight kind '{other}'"),
        },
    }
}

fn wakeups(mark: bool, state_dir: &Path) -> WakeupSnapshot {
    let root = default_root();
    let proc_root = root.join("proc");
    let mut current =
        crate::engine::insight::wakeups::read(&crate::engine::insight::wakeups::root());
    current.awake_ms = crate::engine::insight::wakeups::awake_ms(&proc_root);
    let boot_id = crate::engine::insight::wakeups::boot_id(&proc_root);
    let uptime = crate::engine::insight::wakeups::uptime_s(&proc_root).unwrap_or(0);
    let path = state_dir.join(WAKEUPS_MARK);
    if mark {
        let saved = WakeupMark {
            boot_id,
            uptime_s: uptime,
            awake_ms: current.awake_ms,
            rows: current.rows.clone(),
        };
        if let Ok(json) = serde_json::to_string(&saved) {
            let _ = fs::create_dir_all(state_dir);
            let tmp = path.with_extension("json.tmp");
            if fs::write(&tmp, json).is_ok() {
                let _ = fs::rename(&tmp, &path);
            }
        }
        current.base = "mark".into();
        current.age_s = 0;
        return current;
    }
    let Some(mark) = load_mark(&path) else {
        current.base = "boot".into();
        current.age_s = uptime;
        return current;
    };
    // A mark captured without a boot id cannot be proven to belong to this
    // boot (and counters reset at boot); invalidate it rather than diffing
    // across a reboot.
    if mark.boot_id.is_none() || mark.boot_id != boot_id {
        current.base = "boot".into();
        current.age_s = uptime;
        let _ = fs::remove_file(&path);
        return current;
    }
    let mut diff = crate::engine::insight::wakeups::diff(
        &current,
        &WakeupSnapshot {
            source: current.source.clone(),
            base: "boot".into(),
            age_s: mark.uptime_s,
            awake_ms: mark.awake_ms,
            rows: mark.rows,
        },
    );
    diff.age_s = uptime.saturating_sub(mark.uptime_s);
    diff
}

fn load_mark(path: &Path) -> Option<WakeupMark> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn top_drain() -> TopDrainSnapshot {
    let text = dumpsys(&["batterystats", "--charged"]).unwrap_or_default();
    let mut snapshot = batterystats::parse(&text);
    if snapshot.rows.is_empty() {
        if let Some(alt) = dumpsys(&["batterystats"]) {
            let fallback = batterystats::parse(&alt);
            if !fallback.rows.is_empty() {
                snapshot = fallback;
            }
        }
    }
    if snapshot.rows.is_empty() {
        return snapshot;
    }
    let map = package_map();
    for row in &mut snapshot.rows {
        if let Some(uid) = row.uid.as_deref() {
            if let Some(pkg) = batterystats::uid_numeric(uid).and_then(|u| map.get(&u)) {
                row.label = pkg.clone();
            }
        }
    }
    snapshot
}

fn cpu_now() -> CpuNowSnapshot {
    let root = default_root().join("proc");
    let map = package_map();
    let ms = std::env::var("SURYAPROFILER_CPUNOW_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2_000u64)
        .clamp(100, 10_000);
    cpunow::sample(&root, Duration::from_millis(ms), &map)
}

fn uid_residency() -> UidSnapshot {
    let mut snapshot = uid::read(&default_root());
    let map = package_map();
    for row in &mut snapshot.rows {
        row.package = map.get(&row.uid).cloned();
    }
    snapshot.rows.truncate(uid::MAX_ROWS);
    snapshot
}

fn package_map() -> std::collections::BTreeMap<u32, String> {
    let Some(out) = platform::run("cmd", &["package", "list", "packages", "-U"], CMD_TIMEOUT)
    else {
        return Default::default();
    };
    if !out.success() {
        return Default::default();
    }
    cpunow::parse_package_map(&out.stdout_lossy())
}

fn dumpsys(args: &[&str]) -> Option<String> {
    let bin = super::watcher::dumpsys_bin();
    let out = platform::run(&bin, args, DUMPSYS_TIMEOUT)?;
    if out.timed_out {
        return None;
    }
    let text = out.stdout_lossy();
    (!text.trim().is_empty()).then_some(text)
}

impl Runtime {
    /// Read-only insight result from a short-lived worker thread. No state is
    /// mutated; a failure is logged as a non-fatal `error` event.
    pub(super) fn on_insight(&mut self, payload: InsightPayload) {
        let event = match payload {
            InsightPayload::Wakeups(s) => Event::Wakeups {
                snapshot: Box::new(s),
            },
            InsightPayload::TopDrain(s) => Event::TopDrain {
                snapshot: Box::new(s),
            },
            InsightPayload::CpuNow(s) => Event::CpuNow {
                snapshot: Box::new(s),
            },
            InsightPayload::Cpufreq(s) => Event::Cpufreq {
                snapshot: Box::new(s),
            },
            InsightPayload::Uid(s) => Event::Uid {
                snapshot: Box::new(s),
            },
            InsightPayload::Report(s) => Event::Report {
                snapshot: Box::new(s),
            },
            InsightPayload::Battery(s) => Event::Battery {
                snapshot: Box::new(s),
            },
            InsightPayload::Error { kind, message } => {
                self.log(&format!("insight {kind}: {message}"));
                self.publisher.emit_reliable(&Event::Error {
                    msg: format!("insight {kind}: {message}"),
                });
                return;
            }
        };
        self.publisher.emit(&event);
    }
}
