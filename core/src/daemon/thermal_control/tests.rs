use super::*;
use std::time::Instant;

/// The surya big-cluster OPP table (descending), verified live 2026-12-11.
const BIG_OPPS: [u32; 14] = [
    2_304_000, 2_208_000, 2_169_600, 1_939_200, 1_843_200, 1_708_800, 1_555_200, 1_324_800,
    1_209_600, 1_094_400, 979_200, 806_400, 652_800, 300_000,
];

const MS: u64 = 50;

#[test]
fn engages_after_two_hot_samples_and_steps_down() {
    let mut tc = ThermalControl::new();
    let t0 = Instant::now();
    let hold = Duration::from_secs(15);
    let rec = Duration::from_secs(30);
    let deb = HOT_DEBOUNCE;
    // First hot sample arms the debounce; nothing happens yet.
    assert_eq!(
        tc.observe(Some(43.0), true, deb, hold, rec, t0),
        Action::None
    );
    // Cold again clears the debounce.
    assert_eq!(
        tc.observe(
            Some(39.0),
            true,
            deb,
            hold,
            rec,
            t0 + Duration::from_millis(MS)
        ),
        Action::None
    );
    assert_eq!(tc.hot_since, None);
    // Hot for the debounce window engages with one step.
    assert_eq!(
        tc.observe(
            Some(43.0),
            true,
            deb,
            hold,
            rec,
            t0 + Duration::from_millis(2 * MS)
        ),
        Action::None
    );
    assert_eq!(
        tc.observe(
            Some(43.0),
            true,
            deb,
            hold,
            rec,
            t0 + HOT_DEBOUNCE + Duration::from_millis(2 * MS)
        ),
        Action::Step(1)
    );
    assert_eq!(tc.steps(), 1);
}

#[test]
fn steps_capped_at_two_and_holds_while_warm() {
    let mut tc = ThermalControl::new();
    let t0 = Instant::now();
    let hold = Duration::from_secs(15);
    let rec = Duration::from_secs(30);
    let deb = HOT_DEBOUNCE;
    tc.observe(Some(43.0), true, deb, hold, rec, t0);
    assert_eq!(
        tc.observe(Some(43.0), true, deb, hold, rec, t0 + HOT_DEBOUNCE),
        Action::Step(1)
    );
    assert_eq!(
        tc.observe(Some(44.0), true, deb, hold, rec, t0 + HOT_DEBOUNCE + hold),
        Action::Step(2)
    );
    assert_eq!(
        tc.observe(
            Some(45.0),
            true,
            deb,
            hold,
            rec,
            t0 + HOT_DEBOUNCE + 2 * hold
        ),
        Action::None,
        "MAX_STEPS=2: no third step"
    );
    // Between the thresholds: hold.
    assert_eq!(
        tc.observe(
            Some(41.0),
            true,
            deb,
            hold,
            rec,
            t0 + HOT_DEBOUNCE + 3 * hold
        ),
        Action::None
    );
    assert_eq!(tc.steps(), 2);
}

#[test]
fn recovers_step_by_step_then_restores() {
    let mut tc = ThermalControl::new();
    let t0 = Instant::now();
    let hold = Duration::from_secs(15);
    let rec = Duration::from_secs(30);
    let deb = HOT_DEBOUNCE;
    tc.observe(Some(43.0), true, deb, hold, rec, t0);
    tc.observe(Some(43.0), true, deb, hold, rec, t0 + HOT_DEBOUNCE);
    tc.observe(Some(44.0), true, deb, hold, rec, t0 + HOT_DEBOUNCE + hold);
    assert_eq!(tc.steps(), 2);
    // Cool below RECOVER_C: unstep after the recover hold (30 s past the
    // Step(2) change).
    assert_eq!(
        tc.observe(
            Some(39.0),
            true,
            deb,
            hold,
            rec,
            t0 + HOT_DEBOUNCE + hold + rec
        ),
        Action::Unstep(1)
    );
    assert_eq!(
        tc.observe(
            Some(39.0),
            true,
            deb,
            hold,
            rec,
            t0 + HOT_DEBOUNCE + hold + rec + rec
        ),
        Action::Restore,
        "steps exhausted: back at the profile cap"
    );
    assert_eq!(tc.steps(), 0);
    assert!(!tc.engaged);
}

#[test]
fn disallowed_or_missing_temperature_restores_immediately() {
    let mut tc = ThermalControl::new();
    let t0 = Instant::now();
    let hold = Duration::from_secs(15);
    let deb = HOT_DEBOUNCE;
    tc.observe(Some(43.0), true, deb, hold, Duration::from_secs(30), t0);
    tc.observe(
        Some(43.0),
        true,
        deb,
        hold,
        Duration::from_secs(30),
        t0 + HOT_DEBOUNCE,
    );
    assert!(tc.engaged);
    assert_eq!(
        tc.observe(
            Some(43.0),
            false,
            deb,
            hold,
            Duration::from_secs(30),
            t0 + HOT_DEBOUNCE + Duration::from_millis(MS)
        ),
        Action::Restore,
        "profile switch / screen off snaps back"
    );
    assert_eq!(tc.steps(), 0);
    // Missing temp while engaged fails closed. Re-engage needs the full
    // hot debounce again after a restore.
    tc.observe(
        Some(43.0),
        true,
        deb,
        hold,
        Duration::from_secs(30),
        t0 + HOT_DEBOUNCE + 2 * hold,
    );
    assert_eq!(
        tc.observe(
            Some(43.0),
            true,
            deb,
            hold,
            Duration::from_secs(30),
            t0 + 2 * HOT_DEBOUNCE + 2 * hold
        ),
        Action::Step(1)
    );
    assert_eq!(
        tc.observe(
            None,
            true,
            deb,
            hold,
            Duration::from_secs(30),
            t0 + 2 * HOT_DEBOUNCE + 3 * hold
        ),
        Action::Restore
    );
    // Missing temp while idle is a plain no-op.
    assert_eq!(
        tc.observe(None, true, deb, hold, Duration::from_secs(30), t0),
        Action::None
    );
}

#[test]
fn target_cap_walks_the_verified_opp_table() {
    // Game cap at the top: one step = 2208000, two = 2169600.
    assert_eq!(target_cap(2_304_000, 0, &BIG_OPPS), None);
    assert_eq!(target_cap(2_304_000, 1, &BIG_OPPS), Some(2_208_000));
    assert_eq!(target_cap(2_304_000, 2, &BIG_OPPS), Some(2_169_600));
    assert_eq!(
        target_cap(2_304_000, 3, &BIG_OPPS),
        Some(1_939_200),
        "walks the table, clamped at its end"
    );
    // A cap not on the table never modulates.
    assert_eq!(target_cap(2_000_000, 1, &BIG_OPPS), None);
}

#[test]
fn thresholds_match_the_documented_values() {
    assert_eq!(ENGAGE_C, 42.0);
    assert_eq!(RECOVER_C, 40.0);
    assert_eq!(MAX_STEPS, 2);
    assert_eq!(HOT_DEBOUNCE, Duration::from_secs(20));
}
