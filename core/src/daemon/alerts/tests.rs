use super::*;
use crate::engine::env::EnvSnapshot;

fn cfg() -> DaemonConfig {
    DaemonConfig {
        temp_warn: true,
        drain_alert: true,
        ..DaemonConfig::default()
    }
}

#[test]
fn temperature_warns_once_then_clears() {
    let mut st = AlertState::default();
    let mut cfg = cfg();
    cfg.temp_warn_c = 45.0;
    let mut env = EnvSnapshot {
        battery_temp_c: Some(44.9),
        ..EnvSnapshot::default()
    };
    assert!(st.on_env(&env, &cfg).is_none());
    env.battery_temp_c = Some(45.0);
    let a = st.on_env(&env, &cfg).expect("warning");
    assert!(a.notify);
    assert_eq!(a.kind, "temp");
    assert!(st.on_env(&env, &cfg).is_none(), "no duplicate warning");
    env.battery_temp_c = Some(42.0);
    let a = st.on_env(&env, &cfg).expect("cooled");
    assert!(!a.notify);
    env.battery_temp_c = Some(46.0);
    assert!(st.on_env(&env, &cfg).is_some(), "re-arms after cooling");
}

#[test]
fn temperature_off_config_is_silent() {
    let mut st = AlertState::default();
    let cfg = DaemonConfig {
        temp_warn: false,
        ..DaemonConfig::default()
    };
    let env = EnvSnapshot {
        battery_temp_c: Some(50.0),
        ..EnvSnapshot::default()
    };
    assert!(st.on_env(&env, &cfg).is_none());
}

#[test]
fn drain_reports_high_period() {
    let mut st = AlertState::default();
    let cfg = cfg();
    let start = 1_000_000u64;
    assert!(st
        .on_screen(start, false, Some(80), Some(false), &cfg)
        .is_none());
    let end = start + 2 * 3_600_000;
    let a = st
        .on_screen(end, true, Some(76), Some(false), &cfg)
        .expect("drain report");
    assert!(a.notify, "4% over 2 h = 2%/h, above 1.5");
    assert!(a.title.contains("2.0%/h"));
    assert!(a.body.contains("80% to 76%"));
}

#[test]
fn drain_short_or_charging_is_silent() {
    let mut st = AlertState::default();
    let cfg = cfg();
    let start = 1_000_000u64;
    st.on_screen(start, false, Some(80), Some(false), &cfg);
    let end = start + 10 * 60_000;
    assert!(st
        .on_screen(end, true, Some(79), Some(false), &cfg)
        .is_none());

    st.on_screen(start, false, Some(80), Some(false), &cfg);
    let end = start + 2 * 3_600_000;
    assert!(st
        .on_screen(end, true, Some(70), Some(true), &cfg)
        .is_none());
}

#[test]
fn drain_uses_wall_time_across_suspend() {
    // The daemon process is suspended with the device; a monotonic clock
    // would report only a few awake minutes. Wall time must drive the report.
    let mut st = AlertState::default();
    let cfg = cfg();
    let start = 1_000_000u64;
    st.on_screen(start, false, Some(80), Some(false), &cfg);
    let end = start + 8 * 3_600_000;
    let a = st
        .on_screen(end, true, Some(72), Some(false), &cfg)
        .expect("8 h wall period must be reported");
    assert!(a.body.contains("480 min"), "{}", a.body);
    assert!(!a.notify, "1%/h is below 1.5");
}

#[test]
fn drain_without_start_pct_is_silent() {
    let mut st = AlertState::default();
    let cfg = cfg();
    let start = 1_000_000u64;
    st.on_screen(start, false, None, Some(false), &cfg);
    let end = start + 2 * 3_600_000;
    assert!(st
        .on_screen(end, true, Some(70), Some(false), &cfg)
        .is_none());
}
