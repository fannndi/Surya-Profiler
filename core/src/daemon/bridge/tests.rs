//! Bridge state/release tests.

use super::holds::DevOptionsSaved;
use super::*;

#[test]
fn holds_file_roundtrip() {
    let dir = super::super::test_util::tmpdir("bridge-holds");
    let f = HoldsFile {
        saver_held: true,
        saver_saved: true,
        input_suspend_held: true,
        input_suspend_saved: Some("0".into()),
        dev_options_held: true,
        dev_options_saved: DevOptionsSaved {
            development_settings: Some("1".into()),
            adb: Some("1".into()),
            adb_wifi: Some("0".into()),
        },
        thermal_held: true,
        thermal_saved_sconfig: Some(0),
        thermal_profile: Some("game".into()),
        thermal_yield: Some(12),
    };
    std::fs::write(dir.join("holds.json"), serde_json::to_string(&f).unwrap()).unwrap();
    let publisher = Publisher::new();
    let bridge = Bridge::recover(&dir, publisher, None);
    let st = bridge.lock();
    assert!(st.holds.saver_held);
    assert!(st.holds.saver_saved);
    assert!(st.holds.input_suspend_held);
    assert_eq!(st.holds.input_suspend_saved.as_deref(), Some("0"));
    assert!(st.holds.dev_options_held);
    assert_eq!(st.holds.dev_options_saved.adb.as_deref(), Some("1"));
    drop(st);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn blocked_bridge_ignores_syncs() {
    let dir = super::super::test_util::tmpdir("bridge-blocked");
    let bridge = Bridge::recover(&dir, Publisher::new(), None);
    bridge.blocked.store(true, Ordering::Release);
    let ctx = SyncCtx {
        enabled: true,
        last_real: Some("com.p".into()),
        screen_on: true,
        locked: false,
        dynamic: true,
        app_map: [("com.p".to_string(), "powersave".to_string())]
            .into_iter()
            .collect(),
        multi_window: false,
        live_saver: false,
        profile: Some("powersave".into()),
        custom_thermal: true,
        rnd_input_suspend: true,
        wifi_keep: false,
        thread_affinity: false,
        app_downscale: std::collections::BTreeMap::new(),
        display_scale: "off".into(),
        animation_scale: "off".into(),
        hide_dev_options: false,
        dev_hide_apps: Default::default(),
        prearm: None,
    };
    bridge.sync(&ctx);
    let st = bridge.lock();
    assert!(!st.holds.saver_held);
    assert!(!st.holds.input_suspend_held);
    drop(st);
    bridge.resume();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn release_all_reports_a_failed_saver_restore() {
    let _g = crate::daemon::settings::TEST_ENV_LOCK
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let dir = super::super::test_util::tmpdir("bridge-release-fail");
    let script = dir.join("settings-fail");
    fs::write(&script, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(
        dir.join("holds.json"),
        r#"{"saver_held":true,"saver_saved":false,
            "input_suspend_held":false,"input_suspend_saved":null,
            "thermal_held":false,"thermal_saved_sconfig":null,
            "thermal_profile":null,"thermal_yield":null}"#,
    )
    .unwrap();

    std::env::set_var(settings::SETTINGS_BIN_ENV, &script);
    let bridge = Bridge::recover(&dir, Publisher::new(), None);
    let report = bridge.release_all();
    std::env::remove_var(settings::SETTINGS_BIN_ENV);

    assert!(!report.saver_ok, "{report:?}");
    assert!(!report.ok());
    assert_eq!(report.failures(), vec!["saver"]);
    // A failed release must keep the hold persisted for the next retry.
    let v: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(dir.join("holds.json")).unwrap()).unwrap();
    assert_eq!(v["saver_held"], true, "{v:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn corrupt_side_ledger_blocks_its_surface_from_capturing() {
    // A corrupt display.json means the user's original wm values are gone.
    // The display surface must fail closed for the session: no capture, no
    // apply — otherwise the sync would record our own downscaled preset as
    // the "original" and the real 1080x2400 override is lost forever.
    let lock = crate::daemon::settings::TEST_ENV_LOCK
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let dir = super::super::test_util::tmpdir("bridge-corrupt-side");

    // Fake `wm`: print the live override for reads, accept writes silently.
    // During the test no override file exists yet, so a read would report
    // the physical values; the gate must prevent the capture entirely.
    let wm_log = dir.join("wm-cmds");
    fs::write(
        dir.join("wm.sh"),
        format!(
            "#!/bin/sh\necho \"$@\" >> {:?}\ncase \"$1 $2\" in\n\
             \"size size\") if [ -f {:?} ]; then echo \"Override size: $(cat {:?})\"; else echo \"Physical size: 1080x2400\"; fi ;;\n\
             \"density density\") if [ -f {:?} ]; then echo \"Override density: $(cat {:?})\"; else echo \"Physical density: 440\"; fi ;;\n\
             esac\nexit 0\n",
            wm_log.display().to_string(),
            dir.join("wm-size").display().to_string(),
            dir.join("wm-size").display().to_string(),
            dir.join("wm-density").display().to_string(),
            dir.join("wm-density").display().to_string(),
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir.join("wm.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::env::set_var("SURYAPROFILER_WM_BIN", dir.join("wm.sh"));

    fs::write(dir.join("display.json"), "{corrupt").unwrap();
    let bridge = Bridge::recover(&dir, Publisher::new(), None);
    let ctx = SyncCtx {
        enabled: true,
        last_real: Some("com.p".into()),
        screen_on: true,
        locked: false,
        dynamic: true,
        app_map: Default::default(),
        multi_window: false,
        live_saver: false,
        profile: Some("balance".into()),
        custom_thermal: false,
        rnd_input_suspend: false,
        wifi_keep: false,
        thread_affinity: false,
        app_downscale: Default::default(),
        display_scale: "hd".into(),
        animation_scale: "off".into(),
        hide_dev_options: false,
        dev_hide_apps: Default::default(),
        prearm: None,
    };
    bridge.sync(&ctx);
    std::env::remove_var("SURYAPROFILER_WM_BIN");

    let st = bridge.lock();
    // Fail closed: the surface never engaged, no capture was taken.
    assert!(
        !st.display.active(),
        "corrupt ledger must block the display capture"
    );
    drop(st);

    // The corrupt ledger was not rewritten with a captured "original".
    let contents = fs::read_to_string(dir.join("display.json")).unwrap();
    assert!(contents.contains("{corrupt"), "ledger must stay untouched");
    // And `wm` was never invoked.
    assert!(
        !wm_log.exists(),
        "the gated surface must not spawn wm: {:?}",
        fs::read_to_string(&wm_log).unwrap_or_default()
    );
    drop(lock);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn dev_options_restore_deletes_absent_keys_instead_of_writing_zero() {
    // A key captured as absent must never be restored as a fabricated "0"
    // (a value the user never had — the framework default for the
    // developer-settings master switch is on). delete-when-present, skip
    // when already absent; `put 0` is always wrong here.
    let lock = crate::daemon::settings::TEST_ENV_LOCK
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let dir = super::super::test_util::tmpdir("bridge-devopt-restore");

    // Stateful fake `settings`: per-key files under a temp dir, command
    // log for assertions.
    let fake = dir.join("fake-settings");
    fs::create_dir_all(&fake).unwrap();
    fs::write(
        dir.join("settings.sh"),
        format!(
            "#!/bin/sh\nD={:?}\necho \"$@\" >> \"$D/cmds\"\ncase \"$1\" in\n\
             get) if [ -f \"$D/$3\" ]; then cat \"$D/$3\"; else echo null; fi ;;\n\
             put) echo \"$4\" > \"$D/$3\" ;;\n\
             delete) rm -f \"$D/$3\" ;;\nesac\nexit 0\n",
            fake.display().to_string()
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir.join("settings.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::env::set_var(settings::SETTINGS_BIN_ENV, dir.join("settings.sh"));

    // Capture point: adb_wifi_enabled was ABSENT; something set it to "1"
    // while the hold was live, so the restore must delete (not write 0
    // over 1).
    fs::write(fake.join(settings::DEV_SETTINGS_KEY), "1").unwrap();
    fs::write(fake.join(settings::ADB_KEY), "1").unwrap();
    fs::write(fake.join(settings::ADB_WIFI_KEY), "1").unwrap();
    fs::write(
        dir.join("holds.json"),
        r#"{"saver_held":false,"saver_saved":false,
            "input_suspend_held":false,"input_suspend_saved":null,
            "dev_options_held":true,
            "dev_options_saved":{"development_settings":"1","adb":"1"},
            "thermal_held":false,"thermal_saved_sconfig":null,
            "thermal_profile":null,"thermal_yield":null}"#,
    )
    .unwrap();

    let bridge = Bridge::recover(&dir, Publisher::new(), None);
    let ctx = SyncCtx {
        enabled: true,
        last_real: Some("com.p".into()),
        screen_on: true,
        locked: false,
        dynamic: true,
        app_map: Default::default(),
        multi_window: false,
        live_saver: false,
        profile: None,
        custom_thermal: false,
        rnd_input_suspend: false,
        wifi_keep: false,
        thread_affinity: false,
        app_downscale: Default::default(),
        display_scale: "off".into(),
        animation_scale: "off".into(),
        // No selected app in front: the hold disengages -> Restore.
        hide_dev_options: true,
        dev_hide_apps: Default::default(),
        prearm: None,
    };
    bridge.sync(&ctx);
    std::env::remove_var(settings::SETTINGS_BIN_ENV);

    let cmds = fs::read_to_string(fake.join("cmds")).unwrap();
    let put_dev = format!("put global {} 1", settings::DEV_SETTINGS_KEY);
    let put_adb = format!("put global {} 1", settings::ADB_KEY);
    let put_wifi_zero = format!("put global {} 0", settings::ADB_WIFI_KEY);
    let read_wifi = format!("get global {}", settings::ADB_WIFI_KEY);
    assert!(cmds.contains(&put_dev), "{cmds}");
    assert!(cmds.contains(&put_adb), "{cmds}");
    assert!(
        !cmds.contains(&put_wifi_zero),
        "a fabricated 0 must never be restored: {cmds}"
    );
    // delete_verified probes the key first; present -> an explicit delete,
    // absent -> no write at all.
    let delete_wifi = format!("delete global {}", settings::ADB_WIFI_KEY);
    assert!(cmds.contains(&read_wifi), "{cmds}");
    assert!(cmds.contains(&delete_wifi), "{cmds}");
    // The hold is released.
    let st = bridge.lock();
    assert!(!st.holds.dev_options_held);
    drop(st);
    drop(lock);
    let _ = fs::remove_dir_all(&dir);
}
