//! Apply / restore / verify — the only code allowed to write, always guarded.
//!
//! Files:
//! - `store.rs`   state dir: snapshot/state JSON (atomic) + profile loading
//! - `write.rs`   apply a validated plan (ordered, read-back verified)
//! - `restore.rs` write the stock snapshot back (engine OFF)
//! - `verify.rs`  drift detection (read-only)
//!
//! Non-goals: deciding values (`plan.rs`), UI.

mod restore;
mod store;
mod verify;
mod write;

pub use restore::restore;
pub use store::{ensure_stock, Store};
pub use verify::verify_plan;
pub use write::{apply_plan, apply_with_pass2};

/// Guarded single write (catalog guard + node write) for daemon-side
/// maintenance windows — same gate as every engine write.
pub fn guarded_write(path: &str, value: &str) -> Result<(), String> {
    write::write_one(path, value)
}

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn default_state_dir() -> PathBuf {
    std::env::var("SURYAPROFILER_STATE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/data/adb/suryaprofiler"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapValue {
    pub path: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub created: u64,
    pub device: String,
    pub values: BTreeMap<String, SnapValue>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct State {
    pub active: Option<String>,
    pub updated: u64,
    #[serde(default)]
    pub last_mode: String,
    /// Last value the engine itself wrote and verified, per key.
    ///
    /// Frequency caps/floors accept a stricter live value as an external
    /// (thermal/QoS) winner. Without this map the engine cannot tell apart
    /// "thermal lowered our cap" from "an earlier profile lowered our cap",
    /// so a profile switch could never raise the cap it just wrote. The map
    /// is persisted with the state so a daemon restart keeps that knowledge.
    #[serde(default)]
    pub written: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct WriteResult {
    pub key: String,
    pub path: String,
    pub resolved: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    pub written: bool,
    pub verified: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LockedKey {
    pub key: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ApplyReport {
    pub mode: String, // "apply" | "restore"
    pub profile: Option<String>,
    pub wrote: usize,
    pub unchanged: usize,
    pub verified: usize,
    pub failed: usize,
    pub locked: Vec<LockedKey>,
    pub results: Vec<WriteResult>,
    /// Plan-level errors (unknown/forbidden keys). Empty for a valid plan.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<String>,
    pub ok: bool,
    pub snapshot_created: bool,
    pub active: Option<String>,
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
}

/// Strict variant: a missing file is `Ok(None)`, but an unreadable/corrupt
/// file is an error. The restore baseline must never be silently replaced by
/// a fresh capture from a tuned device.
fn read_json_strict<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<Option<T>, String> {
    match fs::read_to_string(path) {
        Ok(s) => serde_json::from_str(&s)
            .map(Some)
            .map_err(|e| format!("{}: parse: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: read: {e}", path.display())),
    }
}

/// Atomic JSON write: tmp file in the same directory + fsync + rename, so a
/// crash mid-write can never truncate snapshot.json/state.json (a lost
/// snapshot means a lost restore path).
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir {parent:?}: {e}"))?;
    }
    let s = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state.json");
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!("{name}.tmp.{}.{}", std::process::id(), seq));
    let res = (|| {
        let mut f = fs::File::create(&tmp).map_err(|e| format!("create {tmp:?}: {e}"))?;
        f.write_all(s.as_bytes())
            .map_err(|e| format!("write {tmp:?}: {e}"))?;
        f.sync_all().map_err(|e| format!("fsync {tmp:?}: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("rename {tmp:?} -> {path:?}: {e}"))?;
        // Best effort: fsync the directory so the rename itself is durable.
        if let Some(parent) = path.parent() {
            if let Ok(dir) = fs::File::open(parent) {
                let _ = dir.sync_all();
            }
        }
        Ok(())
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    res
}
