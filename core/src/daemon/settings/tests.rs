//! settings unit tests (split from settings.rs).

use super::*;
use std::fs;

fn env_lock() -> std::sync::MutexGuard<'static, ()> {
    TEST_ENV_LOCK.lock().unwrap_or_else(|p| p.into_inner())
}
use std::path::PathBuf;

/// Fake `settings` script: get/put against a state dir (one file per key).
fn fake_settings(tag: &str) -> (PathBuf, PathBuf) {
    let dir = crate::daemon::test_util::tmpdir(tag);
    let state = dir.join("state");
    fs::create_dir_all(&state).unwrap();
    let script = dir.join("settings");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\ns={}\ncase \"$1\" in\nget) cat \"$s/$2.$3\" 2>/dev/null || true ;;\nput) printf '%s' \"$4\" > \"$s/$2.$3\" ;;\nesac\n",
            state.display()
        ),
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perm = fs::metadata(&script).unwrap().permissions();
        perm.set_mode(0o755);
        fs::set_permissions(&script, perm).unwrap();
    }
    (script, state)
}

#[test]
fn read_put_roundtrip_through_a_fake_binary() {
    let _g = env_lock();
    let (script, _state) = fake_settings("settings-rt");
    let bin = script.to_str().unwrap();

    // unset value -> None (script exits 0 with empty output)
    assert_eq!(read_with(bin, "global", SAVER_KEY), None);

    put_with(bin, "global", SAVER_KEY, "1").unwrap();
    assert_eq!(read_with(bin, "global", SAVER_KEY).as_deref(), Some("1"));

    put_with(bin, "global", SAVER_KEY, "0").unwrap();
    assert_eq!(read_with(bin, "global", SAVER_KEY).as_deref(), Some("0"));
}

#[test]
fn strict_read_distinguishes_absent_from_failure() {
    let _g = env_lock();
    let (script, _state) = fake_settings("settings-strict");
    let bin = script.to_str().unwrap();
    assert_eq!(read_strict_with(bin, "global", ADB_KEY).unwrap(), None);
    put_with(bin, "global", ADB_KEY, "1").unwrap();
    assert_eq!(
        read_strict_with(bin, "global", ADB_KEY).unwrap().as_deref(),
        Some("1")
    );
    assert!(read_strict_with("/nonexistent/settings-bin", "global", ADB_KEY).is_err());

    let dir = crate::daemon::test_util::tmpdir("settings-strict-fail");
    let fail = dir.join("settings-fail");
    fs::write(&fail, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perm = fs::metadata(&fail).unwrap().permissions();
        perm.set_mode(0o755);
        fs::set_permissions(&fail, perm).unwrap();
    }
    assert!(read_strict_with(fail.to_str().unwrap(), "global", ADB_KEY).is_err());
    assert_eq!(read_with(fail.to_str().unwrap(), "global", ADB_KEY), None);
}

#[test]
fn missing_binary_is_none_not_panic() {
    let _g = env_lock();
    assert_eq!(
        read_with("/nonexistent/settings-bin", "global", SAVER_KEY),
        None
    );
    assert!(put_with("/nonexistent/settings-bin", "global", SAVER_KEY, "1").is_err());
}
