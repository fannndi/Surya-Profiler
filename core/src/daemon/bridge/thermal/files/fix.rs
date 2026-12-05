//! Foreign thermal-file removal and directory repair.

use super::*;

pub(crate) fn fix_at(root: &Path) -> Value {
    let config = thermal_base(root).join("config");
    let on_device = root == Path::new("/");
    let foreign_before = scan_at(root)["foreign"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    // A corrupted `/data/vendor/thermal` tree can leave `config` as a file;
    // create_dir_all then fails forever. Rebuild it like Scene's
    // `clear_thermal_dir` (chattr -i first, then remove + recreate).
    let mut config_rebuilt = false;
    if config.exists() && !config.is_dir() {
        if on_device {
            let _ = crate::platform::run(
                "/system/bin/chattr",
                &["-R", "-i", &config.display().to_string()],
                std::time::Duration::from_secs(10),
            );
        }
        let _ = fs::remove_file(&config);
        config_rebuilt = fs::create_dir_all(&config).is_ok();
    }

    let chattr_ok = on_device
        .then(|| {
            crate::platform::run(
                "/system/bin/chattr",
                &["-R", "-i", &config.display().to_string()],
                std::time::Duration::from_secs(10),
            )
        })
        .flatten()
        .map(|o| o.success());

    let mut removed = Vec::new();
    let mut failed = Vec::new();
    if let Ok(rd) = fs::read_dir(&config) {
        for e in rd.flatten() {
            let path = e.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if owned_name(&config, name) {
                continue; // never remove evidence-owned files
            }
            match fs::remove_file(&path) {
                Ok(()) => removed.push(name.to_string()),
                Err(err) => failed.push(format!("{name}: {err}")),
            }
        }
    }

    let restorecon_ok = on_device
        .then(|| {
            crate::platform::run(
                "/system/bin/restorecon",
                &["-DFR", &config.display().to_string()],
                std::time::Duration::from_secs(20),
            )
        })
        .flatten()
        .map(|o| o.success());

    let after = scan_at(root);
    json!({
        "foreign_before": foreign_before.len(),
        "removed": removed,
        "failed": failed,
        "config_rebuilt": config_rebuilt,
        "chattr_ok": chattr_ok,
        "restorecon_ok": restorecon_ok,
        "clean_after": after["clean"],
        "foreign_after": after["foreign"],
    })
}
