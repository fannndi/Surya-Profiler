//! Privacy system mod: FLAG_SECURE removal without touching the ROM.
//!
//! The CLI patches the device's own `services.jar` and (MIUI)
//! `miui-services.jar` in `/data`, installs a boot script that bind-mounts
//! the patched copies over the stock paths *before zygote*, and reports
//! whether the live framework is stock, patched, or waiting for a reboot.
//!
//! The original files are never written. The mount is volatile; the boot
//! script re-applies it on every boot and fails closed on a hash mismatch.

mod apply;
mod dex;
mod jar;
mod script;

pub use apply::{apply_now, unapply_now};

mod status;

use crate::platform;
use std::fs;
use std::path::Path;
use std::time::Duration;

pub use script::PRIVACY_DIR;
use status::{build_fingerprint, read_manifest, write_manifest, Component, Manifest, SCHEMA};
pub use status::{status, ComponentStatus, Status};

pub const BUILD: &str = "V14.0.2.0.SJGIDXM";
pub const SERVICES_STOCK_SHA: &str =
    "2205c7e77e62e002b25713385dd2fbd27268a009ad562cc7d495d2df6ca6799f";
pub const MIUI_STOCK_SHA: &str = "ce0395d92e8e052807c6ef519e4d6f800edb35251f6e5874896b0a97d0fc47c2";

fn chcon_system_file(path: &str) -> Result<(), String> {
    let out = platform::run(
        "/system/bin/chcon",
        &["u:object_r:system_file:s0", path],
        Duration::from_secs(5),
    )
    .ok_or_else(|| format!("chcon {path}: spawn failed"))?;
    if out.success() {
        Ok(())
    } else {
        Err(format!("chcon {path}: {}", out.stderr_lossy().trim()))
    }
}

fn patch_into(
    id: &str,
    stock: &str,
    stock_sha: &str,
    patched: &str,
    class_name: &str,
    method: &str,
    proto: &str,
) -> Result<Component, String> {
    let live = jar::sha256_file(Path::new(stock))?;
    if live != stock_sha {
        return Err(format!(
            "{stock}: stock hash {live} does not match {stock_sha} (ROM changed?); refusing"
        ));
    }
    let patch = jar::patch_jar(
        Path::new(stock),
        Path::new(patched),
        class_name,
        method,
        proto,
    )?;
    chcon_system_file(patched)?;
    Ok(Component {
        id: id.into(),
        stock_path: stock.into(),
        patched_path: patched.into(),
        stock_sha256: patch.stock_sha256,
        patched_sha256: patch.patched_sha256,
        dex_entry: patch.entry,
        method: format!("{class_name}.{method}{proto}"),
    })
}

/// Read-only status. Safe to call while the mount is active.
pub fn install() -> Result<Status, String> {
    let build = build_fingerprint();
    if build != BUILD {
        return Err(format!(
            "unsupported build {build:?} (expected {BUILD:?}); nothing changed"
        ));
    }
    let current = status();
    if current.active {
        return Err("privacy mod is active; remove + reboot before reinstalling".into());
    }
    fs::create_dir_all(PRIVACY_DIR).map_err(|e| format!("{PRIVACY_DIR}: {e}"))?;

    let mut components = vec![patch_into(
        "services",
        script::SERVICES_JAR,
        SERVICES_STOCK_SHA,
        &format!("{PRIVACY_DIR}/services.jar"),
        "Lcom/android/server/wm/WindowState;",
        "isSecureLocked",
        "()Z",
    )?];

    if Path::new(script::MIUI_SERVICES_JAR).exists() {
        components.push(patch_into(
            "miui_services",
            script::MIUI_SERVICES_JAR,
            MIUI_STOCK_SHA,
            &format!("{PRIVACY_DIR}/miui-services.jar"),
            "Lcom/android/server/wm/WindowStateAnimatorImpl;",
            "isAllowedDisableScreenshot",
            "(Lcom/android/server/wm/WindowState;)Z",
        )?);
    }

    let created_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    write_manifest(&Manifest {
        schema: SCHEMA,
        build,
        created_unix,
        components: components.clone(),
    })?;

    let mounts: Vec<script::Mount<'_>> = components
        .iter()
        .map(|c| script::Mount {
            stock: &c.stock_path,
            patched: &c.patched_path,
            stock_sha256: &c.stock_sha256,
            patched_sha256: &c.patched_sha256,
        })
        .collect();
    script::install(&mounts)?;

    for f in ["disable", "boot_count", "last_boot_id"] {
        let _ = fs::remove_file(Path::new(PRIVACY_DIR).join(f));
    }
    Ok(status())
}

/// Remove the boot script and patched copies. The live mount (if any) stays
/// until the next reboot; `pending_reboot` reports that.
pub fn remove() -> Result<Status, String> {
    // Arm the fail-closed sentinel before touching the scripts. If removing
    // one of them fails halfway, the surviving copy still exits immediately
    // at boot instead of mounting a half-removed mod.
    let _ = fs::write(Path::new(PRIVACY_DIR).join("disable"), b"disabled\n");
    script::remove()?;
    // Keep the manifest + patched copies: the live mount (if any) is still
    // active and status needs the hashes to report it. A later install
    // overwrites them; a reboot leaves them unused.
    for f in ["boot_count", "last_boot_id"] {
        let _ = fs::remove_file(Path::new(PRIVACY_DIR).join(f));
    }
    Ok(status())
}

#[cfg(test)]
mod tests;
