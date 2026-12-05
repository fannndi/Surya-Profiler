//! Manual (soft) apply/unapply of the patched framework jars.

use super::*;

/// Optional fast apply: mount the patched jars in init's namespace and
/// restart zygote. The caller loses its process on success.
///
/// This is the manual twin of the boot script and must keep the same
/// safety gate: pinned build, live stock hash, patched hash and SELinux
/// label. A corrupt/obsolete patched jar must never reach zygote.
pub fn apply_now() -> Result<(), String> {
    if status().active {
        return Ok(());
    }
    let build = build_fingerprint();
    if build != BUILD {
        return Err(format!(
            "unsupported build {build:?} (expected {BUILD:?}); refusing to mount"
        ));
    }
    let m = read_manifest().ok_or("not installed")?;
    for c in &m.components {
        let live = jar::sha256_file(Path::new(&c.stock_path))?;
        if live != c.stock_sha256 {
            return Err(format!(
                "{}: stock hash {live} does not match {}; refusing to mount",
                c.stock_path, c.stock_sha256
            ));
        }
        let patched = jar::sha256_file(Path::new(&c.patched_path))?;
        if patched != c.patched_sha256 {
            return Err(format!(
                "{}: patched hash {patched} does not match {}; refusing to mount",
                c.patched_path, c.patched_sha256
            ));
        }
        chcon_system_file(&c.patched_path)?;
    }

    let mut mounted: Vec<&str> = Vec::new();
    for c in &m.components {
        let out = platform::run(
            "/system/bin/nsenter",
            &[
                "-t",
                "1",
                "-m",
                "--",
                "/system/bin/mount",
                "-o",
                "bind",
                &c.patched_path,
                &c.stock_path,
            ],
            Duration::from_secs(10),
        )
        .ok_or("nsenter: spawn failed")?;
        if !out.success() {
            // Roll back the components mounted before this one; leaving a
            // mixed framework is worse than a clean failure.
            for path in mounted.iter().rev() {
                let _ = platform::run(
                    "/system/bin/nsenter",
                    &["-t", "1", "-m", "--", "/system/bin/umount", path],
                    Duration::from_secs(10),
                );
            }
            return Err(format!(
                "mount {}: {}",
                c.stock_path,
                out.stderr_lossy().trim()
            ));
        }
        mounted.push(&c.stock_path);
    }

    // Read back the live hashes before touching zygote: a successful mount
    // exit code is not proof that the patched jar is what processes see.
    if !status().active {
        for path in mounted.iter().rev() {
            let _ = platform::run(
                "/system/bin/nsenter",
                &["-t", "1", "-m", "--", "/system/bin/umount", path],
                Duration::from_secs(10),
            );
        }
        return Err("mounted jars did not read back as patched; rolled back".into());
    }

    let out = platform::run(
        "/system/bin/setprop",
        &["ctl.restart", "zygote"],
        Duration::from_secs(5),
    )
    .ok_or("setprop: spawn failed")?;
    if !out.success() {
        return Err(format!(
            "zygote restart failed: {}",
            out.stderr_lossy().trim()
        ));
    }
    Ok(())
}

/// Undo a live mount and restart zygote. Files/scripts are untouched (use
/// `remove` for that); the next full boot is stock either way.
pub fn unapply_now() -> Result<(), String> {
    let manifest = read_manifest();
    let components: Vec<(String, Option<String>)> = match &manifest {
        Some(m) => m
            .components
            .iter()
            .map(|c| (c.stock_path.clone(), Some(c.patched_sha256.clone())))
            .collect(),
        None => vec![
            (script::SERVICES_JAR.to_string(), None),
            (script::MIUI_SERVICES_JAR.to_string(), None),
        ],
    };
    let mut failures = Vec::new();
    for (path, patched_sha) in components {
        // Only umount a component whose live copy is our patched one; umount
        // of a never-mounted jar returns EINVAL and would otherwise abort
        // the whole restore.
        let mounted = match &patched_sha {
            Some(sha) => jar::sha256_file(Path::new(&path)).ok().as_deref() == Some(sha.as_str()),
            None => true,
        };
        if !mounted {
            continue;
        }
        let out = platform::run(
            "/system/bin/nsenter",
            &["-t", "1", "-m", "--", "/system/bin/umount", &path],
            Duration::from_secs(10),
        );
        if out.as_ref().is_none_or(|o| !o.success()) {
            // Without a manifest we cannot prove the component was mounted;
            // preserve the old tolerant behavior for that case.
            if patched_sha.is_some() {
                failures.push(format!(
                    "{path}: {}",
                    out.map(|o| o.stderr_lossy().trim().to_string())
                        .unwrap_or_else(|| "spawn failed".into())
                ));
            }
        }
    }
    if !failures.is_empty() {
        return Err(format!(
            "umount incomplete; zygote not restarted: {}",
            failures.join("; ")
        ));
    }
    let out = platform::run(
        "/system/bin/setprop",
        &["ctl.restart", "zygote"],
        Duration::from_secs(5),
    )
    .ok_or("setprop: spawn failed")?;
    if !out.success() {
        return Err(format!(
            "zygote restart failed: {}",
            out.stderr_lossy().trim()
        ));
    }
    Ok(())
}
