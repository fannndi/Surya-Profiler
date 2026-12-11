//! Host E2E for thermal anticipation: a hot battery steps the Game
//! profile's big-cluster cap down through the real plan, and a cool one
//! walks it back to the profile value.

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

const BIG_CAP: &str = "sys/devices/system/cpu/cpufreq/policy6/scaling_max_freq";
const TEMP: &str = "sys/class/power_supply/battery/temp";

fn spawn(dir: &Path, root: &Path) -> Daemon {
    let state = dir.join("state");
    fs::create_dir_all(&state).unwrap();
    fs::write(
        state.join("profiles.json"),
        r#"{"schema":1,"profiles":[
            {"id":"game","label":"G","params":{
                "policy0.scaling_min_freq":"576000",
                "policy0.scaling_max_freq":"1804800",
                "policy6.scaling_min_freq":"652800",
                "policy6.scaling_max_freq":"2304000"
            }},
            {"id":"balance","label":"B","params":{
                "policy0.scaling_min_freq":"576000",
                "policy0.scaling_max_freq":"1708800",
                "policy6.scaling_min_freq":"652800",
                "policy6.scaling_max_freq":"1939200"
            }}
        ]}"#,
    )
    .unwrap();
    // thermal_anticipation defaults to true: deliberately omitted.
    fs::write(
        dir.join("config.json"),
        r#"{"schema":3,"enabled":true,"dynamic":true,"custom_thermal":false,
            "base_profile":"game"}"#,
    )
    .unwrap();
    let logcat = dir.join("fake-logcat.sh");
    fs::write(
        &logcat,
        "#!/bin/sh\ncase \"$*\" in\n  *-d*) echo \"1 1 1 I wm_resume_activity: [0,1,2,com.miui.home/.Main]\";;\n  *) sleep 60;;\nesac\n",
    )
    .unwrap();
    executable(&logcat);

    for (policy, min, max, freqs) in [
        (
            "policy0",
            "576000",
            "1804800",
            "300000 576000 768000 1017600 1248000 1324800 1497600 1612800 1708800 1804800",
        ),
        (
            "policy6",
            "652800",
            "2304000",
            "300000 652800 806400 979200 1094400 1209600 1324800 1555200 1708800 1843200 1939200 2169600 2208000 2304000",
        ),
    ] {
        let base = format!("sys/devices/system/cpu/cpufreq/{policy}");
        node(root, &format!("{base}/scaling_min_freq"), min);
        node(root, &format!("{base}/scaling_max_freq"), max);
        node(root, &format!("{base}/scaling_available_frequencies"), freqs);
    }
    node(
        root,
        "sys/module/msm_performance/parameters/cpu_min_freq",
        "0:0 1:0 2:0 3:0 4:0 5:0 6:0 7:0",
    );
    node(root, "proc/loadavg", "0.10 0.10 0.10 1/100 123");
    node(root, TEMP, "340"); // 34.0 °C: idle
    node(root, BIG_CAP, "2304000");

    let mut d = Daemon::spawn_env(
        &state,
        &dir.join("config.json"),
        &[
            ("SURYAPROFILER_SYSFS_ROOT", root.to_str().unwrap()),
            ("SURYAPROFILER_LOGCAT_BIN", logcat.to_str().unwrap()),
            ("SURYAPROFILER_THERMAL_DEBOUNCE_MS", "2000"),
            ("SURYAPROFILER_THERMAL_STEP_MS", "5000"),
            ("SURYAPROFILER_THERMAL_RECOVER_MS", "5000"),
        ],
    );
    d.send(json!({"cmd":"hello"}));
    d.send(json!({"cmd":"screen","on":true,"locked":false}));
    d.send(json!({"cmd":"fg","pkg":"com.miui.home"}));
    d.send(json!({"cmd":"user_present"}));
    d.wait_for(
        |v| v["event"] == "applied" && v["profile"] == "game",
        Duration::from_secs(15),
    );
    d
}

fn wait_cap(root: &Path, want: &str, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let text = fs::read_to_string(root.join(BIG_CAP)).unwrap_or_default();
        if text.trim() == want {
            return;
        }
        assert!(Instant::now() < deadline, "{what}; cap={text:?}");
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn hot_battery_modulates_and_cool_battery_restores() {
    let dir = tmp("e2e-thermal-control");
    let root = dir.join("fake-root");
    let mut d = spawn(&dir, &root);

    // Heat up: debounce (2 s) then step 1 → 2208000, later step 2 → 2169600.
    node(&root, TEMP, "432");
    wait_cap(&root, "2208000", "step 1 never engaged");
    wait_cap(&root, "2169600", "step 2 never engaged");

    // Cool down: unstep then restore the profile cap.
    node(&root, TEMP, "395");
    wait_cap(&root, "2208000", "step 1 never recovered");
    wait_cap(&root, "2304000", "the profile cap was never restored");

    // The modulation also survives a reconcile: re-heat and force a
    // re-plan, the override must ride along.
    node(&root, TEMP, "432");
    wait_cap(&root, "2208000", "re-heat never re-engaged");
    d.send(json!({"cmd":"replan"}));
    std::thread::sleep(Duration::from_secs(2));
    let cap = fs::read_to_string(root.join(BIG_CAP)).unwrap_or_default();
    assert_eq!(
        cap.trim(),
        "2208000",
        "a re-plan while hot must keep the modulation"
    );

    d.send(json!({"cmd":"shutdown"}));
    d.wait_for(|v| v["event"] == "bye", Duration::from_secs(5));
}
