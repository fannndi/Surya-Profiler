//! Host E2E for the opt-in interaction-scoped stune boost: a touch episode
//! engages `/dev/stune/top-app/schedtune.boost` and the quiet window
//! releases it, through the real daemon and its 250 ms touch-poll worker.

mod common;

use common::{tmp, Daemon};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

fn node(root: &Path, rel: &str, value: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("{value}\n")).unwrap();
}

fn executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

const STUNE: &str = "dev/stune/top-app/schedtune.boost";

fn interrupts(count: u64) -> String {
    format!(
        "           CPU0       CPU1       CPU2       CPU3       CPU4       CPU5       CPU6       CPU7\n\
         249:         {count}         20         30         40         50         60         70         80  msmgpio-dc   9 Edge      NVT-ts\n"
    )
}

fn spawn(dir: &Path, root: &Path, extra: &[(&str, &str)], config: &str) -> Daemon {
    let state = dir.join("state");
    fs::create_dir_all(&state).unwrap();
    fs::write(
        state.join("profiles.json"),
        r#"{"schema":1,"profiles":[
            {"id":"balance","label":"B","params":{
                "policy0.scaling_min_freq":"576000",
                "policy0.scaling_max_freq":"1708800",
                "policy6.scaling_min_freq":"652800",
                "policy6.scaling_max_freq":"1939200"
            }},
            {"id":"sleep","label":"S","params":{
                "policy0.scaling_min_freq":"576000",
                "policy0.scaling_max_freq":"1017600",
                "policy6.scaling_min_freq":"652800",
                "policy6.scaling_max_freq":"1324800"
            }}
        ]}"#,
    )
    .unwrap();
    fs::write(dir.join("config.json"), config).unwrap();
    let logcat = dir.join("fake-logcat.sh");
    fs::write(
        &logcat,
        "#!/bin/sh\ncase \"$*\" in\n  *-d*) echo \"1 1 1 I wm_resume_activity: [0,1,2,com.miui.home/.Main]\";;\n  *) sleep 60;;\nesac\n",
    )
    .unwrap();
    executable(&logcat);

    let mut env: Vec<(&str, &str)> = vec![
        ("SURYAPROFILER_SYSFS_ROOT", root.to_str().unwrap()),
        ("SURYAPROFILER_LOGCAT_BIN", logcat.to_str().unwrap()),
        ("SURYAPROFILER_STUNE_POLL_MS", "100"),
    ];
    env.extend_from_slice(extra);
    let mut d = Daemon::spawn_env(&state, &dir.join("config.json"), &env);
    d.send(json!({"cmd":"hello"}));
    d.send(json!({"cmd":"screen","on":true,"locked":false}));
    d.send(json!({"cmd":"fg","pkg":"com.miui.home"}));
    d.send(json!({"cmd":"user_present"}));
    d.wait_for(
        |v| v["event"] == "applied" && v["profile"] == "balance",
        Duration::from_secs(15),
    );
    d
}

fn base_nodes(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let root = dir.join("fake-root");
    for (policy, min, max, freqs) in [
        (
            "policy0",
            "576000",
            "1708800",
            "300000 576000 768000 1017600 1248000 1324800 1497600 1612800 1708800",
        ),
        (
            "policy6",
            "652800",
            "1939200",
            "300000 652800 806400 979200 1094400 1209600 1324800 1555200 1708800 1843200 1939200",
        ),
    ] {
        let base = format!("sys/devices/system/cpu/cpufreq/{policy}");
        node(&root, &format!("{base}/scaling_min_freq"), min);
        node(&root, &format!("{base}/scaling_max_freq"), max);
        node(
            &root,
            &format!("{base}/scaling_available_frequencies"),
            freqs,
        );
    }
    node(&root, "proc/loadavg", "0.10 0.10 0.10 1/100 123");
    node(&root, "proc/pressure/cpu", "some avg10=0.30 avg60=0.20 avg300=0.10 total=1\n full avg10=0.00 avg60=0.00 avg300=0.00 total=0\n");
    node(&root, STUNE, "0");
    (root, dir.to_path_buf())
}

#[test]
fn touch_episode_engages_and_the_quiet_window_releases() {
    let dir = tmp("e2e-stune-boost");
    let (root, dir) = base_nodes(&dir);
    node(&root, "proc/interrupts", &interrupts(1000));

    let mut d = spawn(
        &dir,
        &root,
        &[],
        r#"{"schema":3,"enabled":true,"dynamic":true,"custom_thermal":false,
            "stune_boost":true,"base_profile":"balance"}"#,
    );

    // The worker starts on the first supervisor tick (~3 s); its first IRQ
    // read is the baseline, so the touch must be written after that.
    std::thread::sleep(Duration::from_secs(4));
    // A real touch changes the IRQ sum; the worker engages within a poll.
    node(&root, "proc/interrupts", &interrupts(1400));
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let text = fs::read_to_string(root.join(STUNE)).unwrap_or_default();
        if text.trim() == "10" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "stune boost did not engage on touch; file={text:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    // The touch stream goes quiet: 3 s later the pack value returns.
    node(&root, "proc/interrupts", &interrupts(1400));
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let text = fs::read_to_string(root.join(STUNE)).unwrap_or_default();
        if text.trim() == "0" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "stune boost did not release after the quiet window; file={text:?}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }

    d.send(json!({"cmd":"shutdown"}));
    d.wait_for(|v| v["event"] == "bye", Duration::from_secs(5));
}

#[test]
fn game_mapped_foreground_never_engages() {
    let dir = tmp("e2e-stune-boost-game");
    let (root, dir) = base_nodes(&dir);
    node(&root, "proc/interrupts", &interrupts(1000));

    let mut d = spawn(
        &dir,
        &root,
        &[],
        r#"{"schema":3,"enabled":true,"dynamic":true,"custom_thermal":false,
            "stune_boost":true,"base_profile":"balance",
            "app_map":{"com.heavy.game":"game"}}"#,
    );
    // Switch the foreground to a game-mapped package, then "touch".
    d.send(json!({"cmd":"fg","pkg":"com.heavy.game"}));
    std::thread::sleep(Duration::from_secs(4));
    node(&root, "proc/interrupts", &interrupts(1400));
    std::thread::sleep(Duration::from_secs(2));
    let text = fs::read_to_string(root.join(STUNE)).unwrap_or_default();
    assert_eq!(
        text.trim(),
        "0",
        "a game-mapped foreground must never engage the stune boost"
    );

    d.send(json!({"cmd":"shutdown"}));
    d.wait_for(|v| v["event"] == "bye", Duration::from_secs(5));
}

#[test]
fn disabled_feature_writes_nothing() {
    let dir = tmp("e2e-stune-boost-off");
    let (root, dir) = base_nodes(&dir);
    node(&root, "proc/interrupts", &interrupts(1000));

    let mut d = spawn(
        &dir,
        &root,
        &[],
        r#"{"schema":3,"enabled":true,"dynamic":true,"custom_thermal":false,
            "base_profile":"balance"}"#,
    );
    node(&root, "proc/interrupts", &interrupts(1400));
    std::thread::sleep(Duration::from_secs(2));
    let text = fs::read_to_string(root.join(STUNE)).unwrap_or_default();
    assert_eq!(
        text.trim(),
        "0",
        "default-off must not touch the stune node"
    );

    d.send(json!({"cmd":"shutdown"}));
    d.wait_for(|v| v["event"] == "bye", Duration::from_secs(5));
}
