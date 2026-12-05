//! Live MIUI/Android flags read through the `settings` CLI.
//!
//! The daemon runs as root, so reads/writes go through `/system/bin/settings`
//! (binder-free, verified on device). The saver flag is polled on a
//! background thread and cached — the decision loop never blocks on exec.
//!
//! `SURYAPROFILER_SETTINGS_BIN` overrides the binary path (host E2E tests and
//! simulations point it at a script); the `*_with` helpers take an explicit
//! path so tests never touch process globals.

use crate::platform;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// AOSP/MIUI battery saver global.
pub const SAVER_KEY: &str = "low_power";
/// Developer-options / USB-debugging signals read by apps.
pub const DEV_SETTINGS_KEY: &str = "development_settings_enabled";
pub const ADB_KEY: &str = "adb_enabled";
pub const ADB_WIFI_KEY: &str = "adb_wifi_enabled";

const SETTINGS_BIN: &str = "/system/bin/settings";
/// Env override for the settings binary (host tests / simulation).
pub const SETTINGS_BIN_ENV: &str = "SURYAPROFILER_SETTINGS_BIN";
const POLL_MS: u64 = 15_000;

/// Serializes tests that touch the process-global settings env/bin; the
/// real daemon never uses this.
#[cfg(test)]
pub(crate) static TEST_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Resolved settings binary for this process.
pub fn bin_path() -> String {
    if crate::engine::probe::allow_env_overrides() {
        if let Ok(v) = std::env::var(SETTINGS_BIN_ENV) {
            return v;
        }
    }
    SETTINGS_BIN.to_string()
}

/// Cached live saver flag for the decision loop + bridge attribution.
pub struct LiveFlags {
    saver: AtomicBool,
}

impl LiveFlags {
    /// Last polled battery-saver value (user + framework, unattributed).
    pub fn saver(&self) -> bool {
        self.saver.load(Ordering::Relaxed)
    }

    /// Write-through: our own `settings put` must be visible immediately, not
    /// after the next poll (otherwise the arbiter attributes it to the user).
    pub fn set_saver(&self, value: bool) {
        self.saver.store(value, Ordering::Relaxed);
    }

    /// Starts the polling thread; lives for the daemon lifetime.
    pub fn spawn() -> Arc<Self> {
        let initial = read_bool("global", SAVER_KEY).unwrap_or(false);
        let me = Arc::new(LiveFlags {
            saver: AtomicBool::new(initial),
        });
        let keep = me.clone();
        let _ = std::thread::Builder::new()
            .name("live-flags".into())
            .spawn(move || loop {
                if let Some(v) = read_bool("global", SAVER_KEY) {
                    keep.saver.store(v, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(POLL_MS));
            });
        me
    }
}

/// `settings get <scope> <key>`; None when the binary or value is missing.
pub fn read(scope: &str, key: &str) -> Option<String> {
    read_with(&bin_path(), scope, key)
}

/// Explicit-binary variant (tests; no process-global state).
pub fn read_with(bin: &str, scope: &str, key: &str) -> Option<String> {
    let out = platform::run(bin, &["get", scope, key], Duration::from_secs(3))?;
    if !out.success() {
        return None;
    }
    let s = out.stdout_lossy().trim().to_string();
    if s.is_empty() || s == "null" {
        None
    } else {
        Some(s)
    }
}

pub fn read_bool(scope: &str, key: &str) -> Option<bool> {
    read(scope, key).map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
}

/// Strict read for captures: a failed/denied/timed-out `settings get` is an
/// error, not an absent key. Captured holds must not turn a transient read
/// failure into `None` and later restore a fabricated `0`.
pub fn read_strict(scope: &str, key: &str) -> Result<Option<String>, String> {
    read_strict_with(&bin_path(), scope, key)
}

pub fn read_strict_with(bin: &str, scope: &str, key: &str) -> Result<Option<String>, String> {
    let out = platform::run(bin, &["get", scope, key], Duration::from_secs(3))
        .ok_or_else(|| format!("{bin}: spawn failed"))?;
    if out.timed_out {
        return Err(format!("{bin} get {scope}/{key}: timeout"));
    }
    if !out.success() {
        return Err(format!(
            "{bin} get {scope}/{key}: {}",
            out.stderr_lossy().trim()
        ));
    }
    let s = out.stdout_lossy().trim().to_string();
    if s.is_empty() || s == "null" {
        Ok(None)
    } else {
        Ok(Some(s))
    }
}

/// `settings put <scope> <key> <value>` (bridge writes).
pub fn put(scope: &str, key: &str, value: &str) -> Result<(), String> {
    put_with(&bin_path(), scope, key, value)
}

/// Put + read-back verification. Service OFF must not report a hold released
/// when the framework silently kept the old value.
pub fn put_verified(scope: &str, key: &str, value: &str) -> Result<(), String> {
    put(scope, key, value)?;
    for _ in 0..4 {
        if read(scope, key).as_deref() == Some(value) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(format!(
        "settings {scope}/{key} read-back is {:?}, wanted {value:?}",
        read(scope, key)
    ))
}

/// Deletes a Settings key and verifies it reads back as absent. Used only by
/// captured holds whose original value was `null`.
pub fn delete_verified(scope: &str, key: &str) -> Result<(), String> {
    if read(scope, key).is_none() {
        return Ok(());
    }
    let bin = bin_path();
    let out = platform::run(&bin, &["delete", scope, key], Duration::from_secs(5))
        .ok_or_else(|| format!("{bin}: spawn failed"))?;
    if !out.success() {
        return Err(out.stderr_lossy().trim().to_string());
    }
    for _ in 0..4 {
        if read(scope, key).is_none() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(format!(
        "settings {scope}/{key} still reads back after delete"
    ))
}

/// Explicit-binary variant (tests; no process-global state).
pub fn put_with(bin: &str, scope: &str, key: &str, value: &str) -> Result<(), String> {
    let out = platform::run(bin, &["put", scope, key, value], Duration::from_secs(5))
        .ok_or_else(|| format!("{bin}: spawn failed"))?;
    if out.success() {
        Ok(())
    } else {
        Err(out.stderr_lossy().trim().to_string())
    }
}

#[cfg(test)]
mod tests;
