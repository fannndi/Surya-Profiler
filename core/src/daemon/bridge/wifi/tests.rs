use super::*;
use std::collections::{BTreeMap, BTreeSet};

fn ctx(screen_on: bool, wifi_keep: bool) -> SyncCtx {
    SyncCtx {
        enabled: true,
        last_real: None,
        screen_on,
        locked: false,
        dynamic: true,
        app_map: BTreeMap::new(),
        multi_window: false,
        live_saver: false,
        profile: None,
        custom_thermal: false,
        rnd_input_suspend: false,
        wifi_keep,
        thread_affinity: false,
        app_downscale: BTreeMap::new(),
        display_scale: "off".into(),
        animation_scale: "off".into(),
        hide_dev_options: false,
        dev_hide_apps: BTreeSet::new(),
        prearm: None,
    }
}

#[test]
fn disabled_resets_without_touching_wifi() {
    let mut st = WifiState {
        screen_off: true,
        was_on: true,
        ..WifiState::default()
    };
    assert_eq!(plan(&mut st, &ctx(false, false)), WifiAction::None);
    assert!(!st.screen_off);
    assert!(!st.was_on);
}

#[test]
fn screen_on_resets_the_capture() {
    let mut st = WifiState {
        screen_off: true,
        was_on: true,
        failures: 1,
        ..WifiState::default()
    };
    assert_eq!(plan(&mut st, &ctx(true, true)), WifiAction::None);
    assert!(!st.screen_off);
    assert!(!st.was_on);
    assert_eq!(st.failures, 0);
}

#[test]
fn capture_precedes_any_reenable() {
    let mut st = WifiState::default();
    assert_eq!(plan(&mut st, &ctx(false, true)), WifiAction::Capture);
    // While the capture is pending, nothing else is planned (a lost capture
    // must not re-enable).
    assert_eq!(plan(&mut st, &ctx(false, true)), WifiAction::None);
    assert!(!apply(
        &mut st,
        &WifiAction::Capture,
        WifiOutcome::Captured(true)
    ));
    // was_on=true -> the first verify after the capture...
    assert_eq!(plan(&mut st, &ctx(false, true)), WifiAction::Reenable);
    // ...and the CHECK_EVERY cadence gates the next one.
    assert_eq!(plan(&mut st, &ctx(false, true)), WifiAction::None);
}

#[test]
fn wifi_off_at_capture_never_reenables() {
    let mut st = WifiState::default();
    assert_eq!(plan(&mut st, &ctx(false, true)), WifiAction::Capture);
    apply(&mut st, &WifiAction::Capture, WifiOutcome::Captured(false));
    assert_eq!(plan(&mut st, &ctx(false, true)), WifiAction::None);
}
