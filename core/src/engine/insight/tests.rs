use super::battery;
use super::batterystats;
use super::cpunow;
use super::wakeups;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "surya-insight-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn w(root: &Path, rel: &str, body: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

#[test]
fn wakeups_group_and_sort_sources() {
    let root = temp_dir("wake");
    w(&root, "wakeup1/name", "wlan_wake\n");
    w(&root, "wakeup1/active_count", "7\n");
    w(&root, "wakeup1/wakeup_count", "3\n");
    w(&root, "wakeup1/total_time_ms", "1200\n");
    w(&root, "wakeup2/name", "wlan_wake\n");
    w(&root, "wakeup2/active_count", "2\n");
    w(&root, "wakeup2/wakeup_count", "1\n");
    w(&root, "wakeup2/total_time_ms", "300\n");
    w(&root, "wakeup3/name", "alarmtimer\n");
    w(&root, "wakeup3/wakeup_count", "9\n");
    let snap = wakeups::read(&root);
    assert_eq!(snap.source, "wakeup");
    assert_eq!(snap.rows.len(), 2);
    assert_eq!(snap.rows[0].name, "wlan_wake");
    assert_eq!(snap.rows[0].awake_ms, 1500);
    assert_eq!(snap.rows[0].active, 9);
    assert_eq!(snap.rows[1].name, "alarmtimer");
    let _ = fs::remove_dir_all(root);
}

#[test]
fn wakeups_reads_uptime_boot_id_and_awake_time() {
    let root = temp_dir("wake-meta");
    w(&root, "proc/uptime", "123.45 0.00\n");
    w(&root, "proc/sys/kernel/random/boot_id", "test-boot\n");
    w(&root, "proc/timer_list", "now at 123000000000 nsecs\n");
    assert_eq!(wakeups::uptime_s(&root.join("proc")), Some(123));
    assert_eq!(
        wakeups::boot_id(&root.join("proc")).as_deref(),
        Some("test-boot")
    );
    assert_eq!(wakeups::awake_ms(&root.join("proc")), Some(123_000));
    let _ = fs::remove_dir_all(root);
}

#[test]
fn wakeups_missing_root_is_none() {
    let snap = wakeups::read(&PathBuf::from("/definitely/not/here"));
    assert_eq!(snap.source, "none");
    assert!(snap.rows.is_empty());
}

#[test]
fn wakeups_diff_saturates_and_filters_zero_rows() {
    let current = wakeups::WakeupSnapshot {
        source: "wakeup".into(),
        base: "boot".into(),
        age_s: 100,
        awake_ms: Some(5000),
        rows: vec![
            wakeups::WakeupRow {
                name: "wlan_wake".into(),
                awake_ms: 2000,
                active: 5,
                wakeups: 2,
                prevent_ms: 1,
            },
            wakeups::WakeupRow {
                name: "alarmtimer".into(),
                awake_ms: 100,
                active: 0,
                wakeups: 0,
                prevent_ms: 0,
            },
            wakeups::WakeupRow {
                name: "zero".into(),
                awake_ms: 0,
                active: 0,
                wakeups: 0,
                prevent_ms: 0,
            },
        ],
    };
    let mark = wakeups::WakeupSnapshot {
        source: "wakeup".into(),
        base: "boot".into(),
        age_s: 50,
        awake_ms: Some(1000),
        rows: vec![wakeups::WakeupRow {
            name: "wlan_wake".into(),
            awake_ms: 1500,
            active: 3,
            wakeups: 1,
            prevent_ms: 0,
        }],
    };
    let diff = wakeups::diff(&current, &mark);
    assert_eq!(diff.base, "mark");
    assert_eq!(diff.age_s, 100);
    assert_eq!(diff.awake_ms, Some(4000));
    assert_eq!(diff.rows.len(), 2);
    assert_eq!(diff.rows[0].awake_ms, 500);
    assert_eq!(diff.rows[0].wakeups, 1);
    assert_eq!(diff.rows[1].name, "alarmtimer");
}

#[test]
fn batterystats_power_rows_and_total() {
    let text = r#"
  Time on battery: 1h 2m 3s
  Estimated power use (mAh):
    Capacity: 5000, Computed drain: 100, actual drain: 0-0
    UID u0a123: 25.2 fg: 1.2 ( cpu=2.0 )
    UID 1000: 10.0
    Screen: 30.0
    CPU: 20.0
  All partial wake locks:
"#;
    let snap = batterystats::parse(text);
    assert_eq!(snap.source, "power");
    assert_eq!(snap.unit, "mAh");
    assert_eq!(snap.total, 100.0);
    assert_eq!(snap.since.as_deref(), Some("1h 2m 3s"));
    assert_eq!(snap.rows.len(), 4);
    assert_eq!(snap.rows[0].value, 30.0);
    assert_eq!(snap.rows[0].kind, "hw");
    assert_eq!(snap.rows[0].share_pct, 30.0);
    assert_eq!(snap.rows[1].label, "UID 10123");
}

#[test]
fn batterystats_falls_back_to_partial_wake_locks() {
    let text = r#"
  All partial wake locks:
    Wake lock u0a123: 1m 2s 3ms partial (4 times) realtime
    Wake lock u0a123: 8s 0ms partial (1 times) realtime
    Wake lock u0a124: 10s 0ms partial (1 times) realtime
"#;
    let snap = batterystats::parse(text);
    assert_eq!(snap.source, "wake");
    assert_eq!(snap.unit, "s");
    assert_eq!(snap.rows.len(), 2);
    // 62.003 + 8 = 70.003 s for u0a123.
    assert!((snap.rows[0].value - 70.003).abs() < 0.01);
    assert_eq!(snap.rows[0].label, "UID 10123");
}

#[test]
fn batterystats_power_stops_before_wake_lock_section() {
    let text = r#"
  Estimated power use (mAh):
    Capacity: 5000, Computed drain: 100, actual drain: 0-0
    UID u0a123: 25.2
  All partial wake locks:
    Wake lock u0a123: 1m 0s 0ms partial (1 times) realtime
"#;
    let snap = batterystats::parse(text);
    assert_eq!(snap.source, "power");
    assert_eq!(
        snap.rows.len(),
        1,
        "wake-lock rows must not leak into power"
    );
    assert_eq!(snap.rows[0].label, "UID 10123");
}

#[test]
fn batterystats_none_when_sections_absent() {
    let snap = batterystats::parse("Battery History:\n  nothing\n");
    assert_eq!(snap.source, "none");
    assert!(snap.rows.is_empty());
}

#[test]
fn cpunow_parses_package_map() {
    let map = cpunow::parse_package_map("package:com.foo uid:10123\npackage:com.bar uid:10124\n");
    assert_eq!(map.get(&10123).map(String::as_str), Some("com.foo"));
    assert_eq!(map.get(&10124).map(String::as_str), Some("com.bar"));
}

#[test]
fn cpunow_samples_fake_proc() {
    let root = temp_dir("cpu");
    // Two samples are needed; write one process and let the sampler read the
    // same stat twice (delta 0), plus a second process that advances.
    w(
        &root,
        "123/stat",
        "123 (foo) S 1 2 3 4 5 6 7 8 9 10 20 30 0 0\n",
    );
    w(
        &root,
        "123/status",
        "Name:\tfoo\nUid:\t10123\t10123\t10123\t10123\n",
    );
    let empty = std::collections::BTreeMap::new();
    let snap = cpunow::sample(&root, Duration::from_millis(20), &empty);
    // No delta between identical reads -> no invented rows.
    assert!(snap.rows.is_empty());
    assert!(snap.elapsed_ms >= 20);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn cpufreq_residency_reads_both_policies_and_the_floor_share() {
    let root = temp_dir("cpufreq");
    let base = root.join("sys/devices/system/cpu/cpufreq");
    for (policy, min, rows) in [
        ("policy0", "576000", "300000 0\n576000 900\n1017600 100\n"),
        ("policy6", "652800", "300000 1\n652800 800\n1843200 199\n"),
    ] {
        let dir = base.join(policy);
        fs::create_dir_all(dir.join("stats")).unwrap();
        fs::write(dir.join("stats/time_in_state"), rows).unwrap();
        fs::write(dir.join("scaling_min_freq"), format!("{min}\n")).unwrap();
        fs::write(dir.join("cpuinfo_min_freq"), "300000\n").unwrap();
        fs::write(dir.join("scaling_cur_freq"), format!("{min}\n")).unwrap();
    }
    let snap = super::cpufreq::read(&root);
    assert_eq!(snap.little.total_ticks, 1000);
    assert_eq!(snap.little.live_min_khz, Some(576000));
    assert_eq!(snap.little.lowest_khz, Some(300000));
    assert_eq!(snap.little.at_floor_pct, 90.0);
    assert_eq!(snap.big.at_floor_pct, 80.0);
    assert_eq!(snap.big.states.last().unwrap().khz, 1843200);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn cpufreq_residency_missing_nodes_degrade_to_empty() {
    let root = temp_dir("cpufreq-empty");
    let snap = super::cpufreq::read(&root);
    assert_eq!(snap.little.total_ticks, 0);
    assert!(snap.little.states.is_empty());
    assert_eq!(snap.little.at_floor_pct, 0.0);
    let _ = fs::remove_dir_all(root);
}

#[test]
fn battery_health_parse() {
    let text = r#"
Current Battery Service state:
  AC powered: false
  USB powered: true
  status: 2
  health: 2
  level: 85
  voltage: 4403
  temperature: 320
  Charge counter: 3731030
  technology: Li-ion
"#;
    let snap = battery::parse(text);
    assert_eq!(snap.health.as_deref(), Some("Good"));
    assert_eq!(snap.health_code, Some(2));
    assert_eq!(snap.level, Some(85));
    assert_eq!(snap.status, Some(2));
    assert_eq!(snap.temp_c, Some(32.0));
    assert_eq!(snap.voltage_v, Some(4.403));
    assert_eq!(snap.charge_counter_uah, Some(3_731_030));
    assert_eq!(snap.technology.as_deref(), Some("Li-ion"));
}
