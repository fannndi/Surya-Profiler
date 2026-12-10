//! Doctor parser tests.

use super::battery::*;
use super::kernel_compat;

fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!(
        "surya-diagnose-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Serializes env-var mutation with the other env-sensitive suites.
static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A fake sysfs root with the core freq surface (a cataloged node reads
/// through `default_root()`/SURYAPROFILER_SYSFS_ROOT in host tests).
fn fake_core_root(dir: &std::path::Path, core: bool) -> std::path::PathBuf {
    let root = dir.join("fake-root");
    for (policy, min, max) in [
        ("policy0", "576000", "1708800"),
        ("policy6", "652800", "1939200"),
    ] {
        let d = root.join(format!("sys/devices/system/cpu/cpufreq/{policy}"));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("scaling_min_freq"), format!("{min}\n")).unwrap();
        std::fs::write(d.join("scaling_max_freq"), format!("{max}\n")).unwrap();
        std::fs::write(d.join("scaling_governor"), "schedutil\n").unwrap();
    }
    if !core {
        std::fs::remove_file(root.join("sys/devices/system/cpu/cpufreq/policy6/scaling_max_freq"))
            .unwrap();
    }
    root
}

#[test]
fn kernel_compat_reports_a_dropped_node_without_failing_core() {
    let lock = ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let dir = tmpdir("kernel-compat");
    fake_core_root(&dir, true);
    std::env::set_var(crate::engine::env::SYSFS_ROOT_ENV, dir.join("fake-root"));
    // The pack touches one node this (fake) kernel does not have.
    std::fs::write(
        dir.join("profiles.json"),
        r#"{"schema":1,"profiles":[{"id":"t","label":"T","desc":"","short":"","hidden":false,"params":{"kernel.sched_latency_ns":"10000000"}}]}"#,
    )
    .unwrap();

    let (pass, detail) = kernel_compat::run(&dir);
    let missing: Vec<&str> = detail["missing"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(missing, ["kernel.sched_latency_ns"], "{detail}");
    assert!(
        detail["core_missing"].as_array().unwrap().is_empty(),
        "{detail}"
    );
    assert!(pass, "a non-core delta must not fail the check: {detail}");

    // A missing CORE node (freq cap) must fail the check critically.
    fake_core_root(&dir, false);
    let (pass2, detail2) = kernel_compat::run(&dir);
    assert!(!pass2, "{detail2}");

    std::env::remove_var(crate::engine::env::SYSFS_ROOT_ENV);
    drop(lock);
}

#[test]
fn parses_stopped_battery_service() {
    let d = parse_battery_dump(
        "Current Battery Service state:\n  (UPDATES STOPPED -- use 'reset' to restart)\n  level: 91\n  scale: 100\n",
    );
    assert!(d.updates_stopped);
    assert_eq!(d.level, Some(91));
    assert_eq!(d.scale, Some(100));
}

#[test]
fn parses_live_battery_service() {
    let d = parse_battery_dump("  level: 99\n  scale: 100\n  status: 2\n");
    assert!(!d.updates_stopped);
    assert_eq!(d.level, Some(99));
    assert_eq!(d.scale, Some(100));
}

#[test]
fn pct_rounding_is_stable() {
    let d = parse_battery_dump("  level: 91\n  scale: 100\n");
    let pct =
        (d.level.unwrap() as u32 * 100 + d.scale.unwrap() as u32 / 2) / d.scale.unwrap() as u32;
    assert_eq!(pct, 91);
}
