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
    assert!(!sync(&mut st, &ctx(false, false)));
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
    assert!(!sync(&mut st, &ctx(true, true)));
    assert!(!st.screen_off);
    assert!(!st.was_on);
    assert_eq!(st.failures, 0);
}
