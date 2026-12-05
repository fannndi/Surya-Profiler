//! Privacy status: manifest, live hashes and the user-facing state.

use super::{jar, script, BUILD, PRIVACY_DIR};
use crate::platform;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::Duration;

pub(super) const SCHEMA: u32 = 1;
pub(super) const MANIFEST: &str = "/data/adb/suryaprofiler/privacy/manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Component {
    pub id: String,
    pub stock_path: String,
    pub patched_path: String,
    pub stock_sha256: String,
    pub patched_sha256: String,
    pub dex_entry: String,
    pub method: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Manifest {
    pub schema: u32,
    pub build: String,
    pub created_unix: u64,
    pub components: Vec<Component>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ComponentStatus {
    pub id: String,
    pub stock_path: String,
    pub patched_path: String,
    pub stock_sha256: String,
    pub patched_sha256: String,
    pub live_sha256: Option<String>,
    /// Hash of the stored patched copy; must equal `patched_sha256` or the
    /// boot script will refuse and `apply now` must not mount it.
    pub patched_live_sha256: Option<String>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub build: String,
    pub target_build: String,
    pub supported: bool,
    pub installed: bool,
    pub active: bool,
    pub pending_reboot: bool,
    pub disabled: bool,
    pub reason: Option<String>,
    pub components: Vec<ComponentStatus>,
}

pub(super) fn build_fingerprint() -> String {
    platform::run(
        "/system/bin/getprop",
        &["ro.build.version.incremental"],
        Duration::from_secs(2),
    )
    .map(|o| o.stdout_lossy().trim().to_string())
    .unwrap_or_default()
}

fn scripts_present() -> bool {
    Path::new(script::POST_MOUNT).exists() || Path::new(script::POST_FS_DATA).exists()
}

pub(super) fn read_manifest() -> Option<Manifest> {
    let raw = fs::read_to_string(MANIFEST).ok()?;
    serde_json::from_str(&raw).ok()
}

fn write_atomic(path: &str, data: &[u8]) -> Result<(), String> {
    let p = Path::new(path);
    if let Some(dir) = p.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = p.with_extension("tmp");
    fs::write(&tmp, data).map_err(|e| format!("{}: {e}", tmp.display()))?;
    fs::rename(&tmp, p).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(())
}

pub(super) fn write_manifest(m: &Manifest) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(m).map_err(|e| e.to_string())?;
    write_atomic(MANIFEST, &data)
}

/// Read-only status. Safe to call while the mount is active.
pub fn status() -> Status {
    let build = build_fingerprint();
    let manifest = read_manifest();
    let disabled = Path::new(PRIVACY_DIR).join("disable").exists();
    let mut components = Vec::new();
    let mut installed = manifest.is_some() && scripts_present();
    let mut reason: Option<String> = None;

    if build != BUILD {
        reason = Some(format!(
            "unsupported build {build:?} (expected {BUILD:?}); no changes"
        ));
    }

    if let Some(m) = &manifest {
        if m.schema != SCHEMA {
            installed = false;
            reason = Some(format!("manifest schema {} is not supported", m.schema));
        }
        for c in &m.components {
            let exists = Path::new(&c.patched_path).exists();
            let patched_live = jar::sha256_file(Path::new(&c.patched_path)).ok();
            let patched_ok = patched_live.as_deref() == Some(c.patched_sha256.as_str());
            installed &= exists && patched_ok;
            let live = jar::sha256_file(Path::new(&c.stock_path)).ok();
            let active = live.as_deref() == Some(c.patched_sha256.as_str());
            if !patched_ok && reason.is_none() {
                reason = Some(format!(
                    "{} is missing/corrupt (hash mismatch); reinstall",
                    c.patched_path
                ));
            }
            if !active
                && live.is_some()
                && live.as_deref() != Some(c.stock_sha256.as_str())
                && reason.is_none()
            {
                reason = Some(format!("{} changed (ROM update?); reinstall", c.stock_path));
            }
            components.push(ComponentStatus {
                id: c.id.clone(),
                stock_path: c.stock_path.clone(),
                patched_path: c.patched_path.clone(),
                stock_sha256: c.stock_sha256.clone(),
                patched_sha256: c.patched_sha256.clone(),
                live_sha256: live,
                patched_live_sha256: patched_live,
                active,
            });
        }
        if m.build != build && reason.is_none() {
            reason = Some(format!(
                "manifest build {:?} != live build {build:?}",
                m.build
            ));
        }
    }

    let active = !components.is_empty() && components.iter().all(|c| c.active);
    let pending_reboot = installed && !active && !disabled && reason.is_none();
    let supported = build == BUILD;
    Status {
        build,
        target_build: BUILD.into(),
        supported,
        installed,
        active,
        pending_reboot,
        disabled,
        reason,
        components,
    }
}
