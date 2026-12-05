//! Host E2E for the read-only insight commands: the daemon must answer
//! `wakeups`, `top_drain`, `cpu_now` and `battery` without touching the
//! decision pipeline.

mod common;

use common::{tmp, Daemon};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::time::Duration;

fn write(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, body).unwrap();
}

#[test]
fn insight_commands_are_read_only_and_answer() {
    let dir = tmp("insight");
    let root = dir.join("fake-root");
    write(&root.join("sys/class/wakeup/wakeup1/name"), "wlan_wake\n");
    write(
        &root.join("sys/class/wakeup/wakeup1/total_time_ms"),
        "1500\n",
    );
    write(&root.join("sys/class/wakeup/wakeup1/wakeup_count"), "3\n");
    write(&root.join("proc/uptime"), "123.45 0.00\n");
    write(&root.join("proc/sys/kernel/random/boot_id"), "test-boot\n");
    write(&root.join("proc/timer_list"), "now at 123000000000 nsecs\n");

    let dumpsys = dir.join("fake-dumpsys.sh");
    write(
        &dumpsys,
        r#"#!/bin/sh
case "$1" in
  batterystats)
    echo "Time on battery: 1h 0m 0s"
    echo "Estimated power use (mAh):"
    echo "  Capacity: 5000, Computed drain: 100, actual drain: 0-0"
    echo "  UID u0a123: 25.2"
    echo "  Screen: 30.0"
    ;;
  battery)
    echo "Current Battery Service state:"
    echo "  health: 2"
    echo "  level: 85"
    echo "  temperature: 320"
    echo "  voltage: 4403"
    ;;
esac
"#,
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dumpsys, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let cfg = dir.join("config.json");
    write(
        &cfg,
        r#"{"schema":3,"enabled":true,"dynamic":true,"base_profile":"balance"}"#,
    );
    let mut d = Daemon::spawn_env(
        &dir,
        &cfg,
        &[
            ("SURYAPROFILER_SYSFS_ROOT", root.to_str().unwrap()),
            ("SURYAPROFILER_DUMPSYS_BIN", dumpsys.to_str().unwrap()),
            ("SURYAPROFILER_CPUNOW_MS", "100"),
        ],
    );

    d.send(json!({"cmd":"hello"}));
    d.wait_for(|v| v["event"] == "hello", Duration::from_secs(5));

    d.send(json!({"cmd":"insight","kind":"wakeups"}));
    let ev = d.wait_for(|v| v["event"] == "wakeups", Duration::from_secs(10));
    assert_eq!(ev["snapshot"]["source"], "wakeup");
    assert_eq!(ev["snapshot"]["rows"][0]["name"], "wlan_wake");
    assert_eq!(ev["snapshot"]["rows"][0]["awake_ms"], 1500);
    assert_eq!(ev["snapshot"]["age_s"], 123);

    d.send(json!({"cmd":"insight","kind":"topdrain"}));
    let ev = d.wait_for(|v| v["event"] == "top_drain", Duration::from_secs(10));
    assert_eq!(ev["snapshot"]["source"], "power");
    assert_eq!(ev["snapshot"]["unit"], "mAh");
    assert_eq!(ev["snapshot"]["total"], 100.0);

    d.send(json!({"cmd":"insight","kind":"cpunow"}));
    let ev = d.wait_for(|v| v["event"] == "cpu_now", Duration::from_secs(10));
    assert!(ev["snapshot"]["rows"].is_array());

    d.send(json!({"cmd":"insight","kind":"battery"}));
    let ev = d.wait_for(|v| v["event"] == "battery", Duration::from_secs(10));
    assert_eq!(ev["snapshot"]["health"], "Good");
    assert_eq!(ev["snapshot"]["level"], 85);

    d.send(json!({"cmd":"shutdown"}));
    let _ = d.wait_for(|v| v["event"] == "bye", Duration::from_secs(10));
}

#[test]
fn temperature_alert_is_emitted_by_the_daemon() {
    let dir = tmp("alert");
    let root = dir.join("fake-root");
    write(&root.join("sys/class/power_supply/battery/temp"), "400\n");
    write(
        &root.join("sys/class/power_supply/battery/capacity"),
        "70\n",
    );
    write(
        &root.join("sys/class/power_supply/battery/status"),
        "Discharging\n",
    );
    let cfg = dir.join("config.json");
    write(
        &cfg,
        r#"{"schema":3,"enabled":true,"dynamic":true,"base_profile":"balance",
            "temp_warn":true,"temp_warn_c":30.0}"#,
    );
    let mut d = Daemon::spawn_env(
        &dir,
        &cfg,
        &[
            ("SURYAPROFILER_SYSFS_ROOT", root.to_str().unwrap()),
            ("SURYAPROFILER_ENV_SAMPLE_MS", "100"),
        ],
    );
    d.send(json!({"cmd":"hello"}));
    let ev = d.wait_for(|v| v["event"] == "alert", Duration::from_secs(10));
    assert_eq!(ev["kind"], "temp");
    assert_eq!(ev["notify"], true);
    assert!(ev["title"].as_str().unwrap().contains("40.0"));
    d.send(json!({"cmd":"shutdown"}));
    let _ = d.wait_for(|v| v["event"] == "bye", Duration::from_secs(10));
}
