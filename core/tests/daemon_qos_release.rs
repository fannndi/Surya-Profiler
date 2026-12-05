//! Host E2E for the opt-in stale MIUI QoS release: a high msm_performance
//! floor is written to zero after the grace, through the real daemon.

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

fn wait_zero(root: &Path, msm: &str, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let text = fs::read_to_string(root.join(msm)).unwrap_or_default();
        if !text.contains("1612800") && !text.contains("1843200") {
            break;
        }
        assert!(Instant::now() < deadline, "{what}; msm={text:?}");
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        fs::read_to_string(root.join(msm)).unwrap().trim(),
        "0:0 1:0 2:0 3:0 4:0 5:0 6:0 7:0"
    );
}

#[test]
fn stale_high_floor_is_released_to_zero() {
    let dir = tmp("e2e-qos-release");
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
    let msm = "sys/module/msm_performance/parameters/cpu_min_freq";
    node(&root, msm, "0:0 1:0 2:0 3:0 4:0 5:0 6:0 7:0");
    node(&root, "proc/loadavg", "0.10 0.10 0.10 1/100 123");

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
        r#"{"schema":3,"enabled":true,"dynamic":true,"custom_thermal":false,
            "qos_release":true,"base_profile":"balance"}"#,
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
            ("SURYAPROFILER_QOS_RELEASE_INTERVAL_MS", "100"),
            ("SURYAPROFILER_QOS_RELEASE_GRACE_MS", "150"),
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

    node(
        &root,
        msm,
        "0:1612800 1:1612800 2:1612800 3:1612800 4:1612800 5:1612800 6:1843200 7:1843200",
    );
    wait_zero(&root, msm, "qos release did not happen");

    // MIUI re-applies the same hint after our write; the next stale window
    // must release it again. This is the read-back race that used to arm the
    // five-minute backoff.
    node(
        &root,
        msm,
        "0:1612800 1:1612800 2:1612800 3:1612800 4:1612800 5:1612800 6:1843200 7:1843200",
    );
    wait_zero(&root, msm, "re-applied floor was not released again");

    d.send(json!({"cmd":"shutdown"}));
    d.wait_for(|v| v["event"] == "bye", Duration::from_secs(5));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn adaptive_release_uses_quiet_and_psi() {
    let dir = tmp("e2e-qos-adaptive");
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
    let msm = "sys/module/msm_performance/parameters/cpu_min_freq";
    node(&root, msm, "0:0 1:0 2:0 3:0 4:0 5:0 6:0 7:0");
    node(&root, "proc/loadavg", "0.10 0.10 0.10 1/100 123");
    node(
        &root,
        "proc/interrupts",
        "           CPU0       CPU1       CPU2       CPU3       CPU4       CPU5       CPU6       CPU7\n\
         249:         10         20         30         40         50         60         70         80  msmgpio-dc   9 Edge      NVT-ts\n",
    );
    node(
        &root,
        "proc/pressure/cpu",
        "some avg10=0.30 avg60=0.20 avg300=0.10 total=1\n\
         full avg10=0.00 avg60=0.00 avg300=0.00 total=0\n",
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
        r#"{"schema":3,"enabled":true,"dynamic":true,"custom_thermal":false,
            "qos_release":true,"qos_release_adaptive":true,"base_profile":"balance"}"#,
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
            ("SURYAPROFILER_QOS_RELEASE_INTERVAL_MS", "100"),
            ("SURYAPROFILER_QOS_RELEASE_ADAPTIVE_INTERVAL_MS", "100"),
            ("SURYAPROFILER_QOS_RELEASE_GRACE_MS", "60000"),
            ("SURYAPROFILER_QOS_RELEASE_QUIET_MS", "150"),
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

    // No touch and low PSI -> adaptive release without the 60 s safe grace.
    node(
        &root,
        msm,
        "0:1612800 1:1612800 2:1612800 3:1612800 4:1612800 5:1612800 6:1843200 7:1843200",
    );
    wait_zero(&root, msm, "adaptive release did not happen");

    // A contended CPU keeps the floor even after the quiet window.
    node(
        &root,
        "proc/pressure/cpu",
        "some avg10=50.00 avg60=40.00 avg300=20.00 total=1\n\
         full avg10=0.00 avg60=0.00 avg300=0.00 total=0\n",
    );
    node(
        &root,
        msm,
        "0:1612800 1:1612800 2:1612800 3:1612800 4:1612800 5:1612800 6:1843200 7:1843200",
    );
    std::thread::sleep(Duration::from_secs(4));
    let text = fs::read_to_string(root.join(msm)).unwrap();
    assert!(
        text.contains("1612800"),
        "high PSI must keep the floor; msm={text:?}"
    );

    node(
        &root,
        "proc/pressure/cpu",
        "some avg10=0.30 avg60=0.20 avg300=0.10 total=1\n\
         full avg10=0.00 avg60=0.00 avg300=0.00 total=0\n",
    );
    wait_zero(&root, msm, "low PSI did not release the floor");

    d.send(json!({"cmd":"shutdown"}));
    d.wait_for(|v| v["event"] == "bye", Duration::from_secs(5));
    let _ = fs::remove_dir_all(&dir);
}
