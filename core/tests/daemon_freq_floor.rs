//! Host E2E for the screen-on floor release audit: MIUI's QoS is gone but a
//! stale `scaling_min_freq` is left behind; the audit must re-assert the
//! active profile's floor through a forced reconcile.

mod common;

use common::{tmp, Daemon};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::time::Duration;

fn node(root: &Path, rel: &str, value: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("{value}\n")).unwrap();
}

fn read_node(root: &Path, rel: &str) -> String {
    fs::read_to_string(root.join(rel))
        .unwrap()
        .trim()
        .to_string()
}

fn executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn screen_on_floorless_audit_reasserts_the_profile_floor() {
    let dir = tmp("e2e-freq-floor");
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
    // MIUI has released its QoS: msm_performance is floorless.
    node(
        &root,
        "sys/module/msm_performance/parameters/cpu_min_freq",
        "0:0 1:0 2:0 3:0 4:0 5:0 6:0 7:0",
    );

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
    fs::write(
        dir.join("config.json"),
        r#"{"schema":3,"enabled":true,"dynamic":true,"base_profile":"balance"}"#,
    )
    .unwrap();
    let logcat = dir.join("fake-logcat.sh");
    fs::write(
        &logcat,
        "#!/bin/sh\ncase \"$*\" in\n  *-d*) echo \"1 1 1 I wm_resume_activity: [0,1,2,com.miui.home/.Main]\";;\n  *) sleep 60;;\nesac\n",
    )
    .unwrap();
    executable(&logcat);

    let mut d = Daemon::spawn_env(
        &state,
        &dir.join("config.json"),
        &[
            ("SURYAPROFILER_SYSFS_ROOT", root.to_str().unwrap()),
            ("SURYAPROFILER_LOGCAT_BIN", logcat.to_str().unwrap()),
            ("SURYAPROFILER_AUDIT_INTERVAL_MS", "100"),
            ("SURYAPROFILER_AUDIT_GRACE_MS", "150"),
        ],
    );

    d.send(json!({"cmd":"hello"}));
    d.send(json!({"cmd":"screen","on":true,"locked":false}));
    d.send(json!({"cmd":"fg","pkg":"com.miui.home"}));
    d.send(json!({"cmd":"user_present"}));
    d.wait_for(
        |v| v["event"] == "applied" && v["profile"] == "balance",
        Duration::from_secs(15),
    );

    // MIUI's boost released, but the policy min remains at the boost floor.
    node(
        &root,
        "sys/devices/system/cpu/cpufreq/policy0/scaling_min_freq",
        "1612800",
    );
    let dec = d.wait_for(
        |v| v["event"] == "decision" && v["trigger"] == "freq_audit",
        Duration::from_secs(15),
    );
    assert_eq!(dec["action"], "apply");
    d.wait_for(
        |v| v["event"] == "applied" && v["profile"] == "balance",
        Duration::from_secs(15),
    );
    assert_eq!(
        read_node(
            &root,
            "sys/devices/system/cpu/cpufreq/policy0/scaling_min_freq"
        ),
        "576000",
        "the audit must restore the profile floor after the MIUI release"
    );

    d.send(json!({"cmd":"shutdown"}));
    d.wait_for(|v| v["event"] == "bye", Duration::from_secs(5));
    let _ = fs::remove_dir_all(&dir);
}
