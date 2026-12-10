use super::*;
use std::time::Instant;

fn harness(grace_ms: u64) -> (QosRelease, Instant) {
    (
        QosRelease::with(Duration::from_millis(1), Duration::from_millis(grace_ms)),
        Instant::now(),
    )
}

fn obs(ext: (u32, u32), desired: (u32, u32), allowed: bool) -> Observe {
    Observe {
        external: Some(ext),
        desired,
        allowed,
        quiet: None,
        psi_cpu_some: None,
    }
}

fn obs_adaptive(ext: (u32, u32), desired: (u32, u32), quiet: Duration, psi: f32) -> Observe {
    Observe {
        external: Some(ext),
        desired,
        allowed: true,
        quiet: Some(quiet),
        psi_cpu_some: Some(psi),
    }
}

#[test]
fn adaptive_releases_after_quiet_and_low_psi() {
    let mut q = QosRelease::with_adaptive(
        Duration::from_millis(1),
        Duration::from_secs(60),
        Duration::from_secs(3),
    );
    assert!(q.set_adaptive(true));
    let high = (1_248_000, 979_200);
    let desired = (576_000, 652_800);
    let t0 = Instant::now();
    assert_eq!(
        q.observe(obs_adaptive(high, desired, Duration::from_secs(2), 0.3), t0),
        Action::None,
        "a touch 2 s ago keeps MIUI's boost"
    );
    assert_eq!(
        q.observe(
            obs_adaptive(high, desired, Duration::from_secs(3), 0.3),
            t0 + Duration::from_millis(2)
        ),
        Action::Release,
        "3 s of quiet + low PSI releases without the 60 s safe grace"
    );
}

#[test]
fn adaptive_recent_touch_wins_even_after_a_long_high_floor() {
    let mut q = QosRelease::with_adaptive(
        Duration::from_millis(1),
        Duration::from_secs(60),
        Duration::from_secs(3),
    );
    q.set_adaptive(true);
    let high = (1_248_000, 979_200);
    let desired = (576_000, 652_800);
    let t0 = Instant::now();
    assert_eq!(
        q.observe(obs_adaptive(high, desired, Duration::from_secs(2), 0.3), t0),
        Action::None
    );
    assert_eq!(
        q.observe(
            obs_adaptive(high, desired, Duration::from_secs(2), 0.3),
            t0 + Duration::from_secs(61)
        ),
        Action::None,
        "the touch, not the value age, is the adaptive gate"
    );
}

#[test]
fn adaptive_high_psi_keeps_the_floor() {
    let mut q = QosRelease::with_adaptive(
        Duration::from_millis(1),
        Duration::from_secs(60),
        Duration::from_secs(3),
    );
    q.set_adaptive(true);
    let high = (1_248_000, 979_200);
    let desired = (576_000, 652_800);
    let t0 = Instant::now();
    assert_eq!(
        q.observe(
            obs_adaptive(high, desired, Duration::from_secs(5), 20.0),
            t0
        ),
        Action::None,
        "a contended CPU keeps the floor even when the touch is quiet"
    );
    assert_eq!(
        q.observe(
            obs_adaptive(high, desired, Duration::from_secs(5), 0.3),
            t0 + Duration::from_millis(2)
        ),
        Action::Release
    );
}

#[test]
fn adaptive_missing_signals_fall_back_to_the_safe_grace() {
    let mut q = QosRelease::with_adaptive(
        Duration::from_millis(1),
        Duration::from_millis(5),
        Duration::from_secs(3),
    );
    q.set_adaptive(true);
    let high = (1_248_000, 979_200);
    let desired = (576_000, 652_800);
    assert_eq!(
        q.observe(obs(high, desired, true), Instant::now()),
        Action::None
    );
    std::thread::sleep(Duration::from_millis(10));
    assert_eq!(
        q.observe(obs(high, desired, true), Instant::now()),
        Action::Release,
        "without the touch/PSI signals the safe 60 s path still works"
    );
}

#[test]
fn high_floor_releases_after_grace_and_only_once_per_episode() {
    let (mut q, t0) = harness(20);
    let high = (1_612_800, 1_843_200);
    let desired = (576_000, 652_800);
    assert_eq!(q.observe(obs(high, desired, true), t0), Action::None);
    std::thread::sleep(Duration::from_millis(25));
    assert_eq!(
        q.observe(obs(high, desired, true), Instant::now()),
        Action::Release
    );
    q.note_result(true, Instant::now());
    assert_eq!(
        q.observe(obs(high, desired, true), Instant::now()),
        Action::None,
        "a new observation starts a new episode after a successful release"
    );
}

#[test]
fn low_floor_or_disallowed_use_resets_the_episode() {
    let (mut q, t0) = harness(10);
    let high = (1_612_800, 1_843_200);
    let desired = (576_000, 652_800);
    q.observe(obs(high, desired, true), t0);
    std::thread::sleep(Duration::from_millis(15));
    assert_eq!(
        q.observe(obs(desired, desired, true), Instant::now()),
        Action::None
    );
    std::thread::sleep(Duration::from_millis(15));
    assert_eq!(
        q.observe(obs(high, desired, false), Instant::now()),
        Action::None
    );
}

#[test]
fn a_changed_boost_value_restarts_the_grace() {
    let (mut q, t0) = harness(10);
    let desired = (576_000, 652_800);
    q.observe(obs((1_612_800, 1_843_200), desired, true), t0);
    std::thread::sleep(Duration::from_millis(15));
    assert_eq!(
        q.observe(obs((1_804_800, 2_304_000), desired, true), Instant::now()),
        Action::None,
        "a new boost tier is not stale yet"
    );
    std::thread::sleep(Duration::from_millis(15));
    assert_eq!(
        q.observe(obs((1_804_800, 2_304_000), desired, true), Instant::now()),
        Action::Release
    );
}

#[test]
fn a_failed_release_backs_off_for_five_minutes() {
    let (mut q, t0) = harness(5);
    let high = (1_612_800, 1_843_200);
    let desired = (576_000, 652_800);
    q.observe(obs(high, desired, true), t0);
    std::thread::sleep(Duration::from_millis(10));
    assert_eq!(
        q.observe(obs(high, desired, true), Instant::now()),
        Action::Release
    );
    q.note_result(false, Instant::now());
    let later = Instant::now() + Duration::from_secs(1);
    assert_eq!(q.observe(obs(high, desired, true), later), Action::None);
    let after_backoff = Instant::now() + Duration::from_secs(301);
    assert_eq!(
        q.observe(obs(high, desired, true), after_backoff),
        Action::Release,
        "after the five-minute backoff the already-stale floor is released"
    );
}

#[test]
fn allowed_samples_feed_the_duty_cycle_summary() {
    let (mut q, t0) = harness(5);
    let desired = (576_000, 652_800);
    let high = (1_248_000, 979_200);
    q.observe(obs(high, desired, true), t0);
    q.observe(obs(desired, desired, true), t0 + Duration::from_secs(1));
    q.observe(obs(high, desired, false), t0 + Duration::from_secs(2));
    let s = q.stats();
    assert_eq!(s.samples, 2, "disallowed samples are not counted");
    assert_eq!(s.low_samples, 1);
    assert_eq!(s.writes, 0);

    q.observe(obs(high, desired, true), Instant::now());
    std::thread::sleep(Duration::from_millis(10));
    assert_eq!(
        q.observe(obs(high, desired, true), Instant::now()),
        Action::Release
    );
    q.note_result(true, Instant::now());
    let later = Instant::now() + Duration::from_secs(301);
    let sum = q.summary(later).expect("summary after five minutes");
    assert_eq!(sum.samples, 4);
    assert_eq!(sum.low_samples, 1);
    assert_eq!(sum.writes, 1);
    assert!(q.summary(later).is_none(), "a summary resets its window");
}

#[test]
fn a_successful_write_retries_after_the_grace_not_five_minutes() {
    let (mut q, t0) = harness(5);
    let high = (1_612_800, 1_843_200);
    let desired = (576_000, 652_800);
    q.observe(obs(high, desired, true), t0);
    std::thread::sleep(Duration::from_millis(10));
    assert_eq!(
        q.observe(obs(high, desired, true), Instant::now()),
        Action::Release
    );
    q.note_result(true, Instant::now());
    let restart = Instant::now();
    assert_eq!(q.observe(obs(high, desired, true), restart), Action::None);
    std::thread::sleep(Duration::from_millis(10));
    assert_eq!(
        q.observe(obs(high, desired, true), Instant::now()),
        Action::Release,
        "a read-back race after a successful write retries after the grace, not five minutes"
    );
}

#[test]
fn reset_clears_a_stale_window_and_backoff() {
    let (mut q, t0) = harness(5);
    let high = (1_612_800, 1_843_200);
    let desired = (576_000, 652_800);
    q.observe(obs(high, desired, true), t0);
    std::thread::sleep(Duration::from_millis(10));
    assert_eq!(
        q.observe(obs(high, desired, true), Instant::now()),
        Action::Release
    );
    q.note_result(false, Instant::now());
    q.reset();
    assert_eq!(q.stats(), QosStats::default());
    assert!(
        q.summary(Instant::now() + Duration::from_secs(301))
            .is_none(),
        "reset drops the rolling window"
    );
    assert_eq!(
        q.observe(obs(high, desired, true), Instant::now()),
        Action::None,
        "a high observation after reset starts a fresh grace"
    );
}

#[test]
fn touch_changes_restart_the_quiet_window() {
    let mut q = QosRelease::with(Duration::from_millis(1), Duration::from_secs(60));
    let t0 = Instant::now();
    q.observe_touch(Some(10), t0);
    assert_eq!(q.quiet(t0), Some(Duration::ZERO));
    q.observe_touch(Some(10), t0 + Duration::from_secs(2));
    assert_eq!(
        q.quiet(t0 + Duration::from_secs(3)),
        Some(Duration::from_secs(3)),
        "an unchanged counter does not restart the window"
    );
    q.observe_touch(Some(11), t0 + Duration::from_secs(2));
    assert_eq!(
        q.quiet(t0 + Duration::from_secs(3)),
        Some(Duration::from_secs(1)),
        "a changed counter restarts the window"
    );
    q.observe_touch(None, t0 + Duration::from_secs(4));
    assert_eq!(
        q.quiet(t0 + Duration::from_secs(5)),
        None,
        "a missing signal disables the adaptive path"
    );
}

#[test]
fn the_catalog_guard_still_rejects_the_qos_node() {
    assert!(
        crate::engine::catalog::guard_path(MSM_MIN_PATH).is_err(),
        "the opt-in writer is the only exception; profiles must stay guarded"
    );
}

#[test]
fn release_value_is_eight_zeroes_without_a_trailing_space() {
    assert!(!RELEASE_VALUE.ends_with(' '));
    let pairs: Vec<&str> = RELEASE_VALUE.split_whitespace().collect();
    assert_eq!(pairs.len(), 8);
    for (cpu, pair) in pairs.iter().enumerate() {
        assert_eq!(*pair, format!("{cpu}:0"));
    }
}

#[test]
fn launch_window_drops_safe_mode_to_a_one_second_cadence() {
    let mut q = QosRelease::with_launch_window(
        Duration::from_secs(15),
        Duration::from_secs(15),
        Duration::from_secs(60),
        Duration::from_secs(3),
        Duration::from_secs(5),
    );
    let t0 = Instant::now();
    q.note_launch(t0);
    assert!(q.due(t0), "first observation runs immediately");
    assert!(
        !q.due(t0 + Duration::from_millis(500)),
        "the launch cadence is 1 s, not the 15 s safe interval"
    );
    assert!(
        q.due(t0 + Duration::from_millis(1200)),
        "the launch cadence is 1 s, not the 15 s safe interval"
    );
}

#[test]
fn launch_window_expires_back_to_the_normal_interval() {
    let mut q = QosRelease::with_launch_window(
        Duration::from_secs(15),
        Duration::from_secs(15),
        Duration::from_secs(60),
        Duration::from_secs(3),
        Duration::from_secs(2),
    );
    let t0 = Instant::now();
    q.note_launch(t0);
    assert!(q.due(t0));
    assert!(q.due(t0 + Duration::from_millis(1200)));
    // Window expired at t0+2 s; only 1.3 s has passed since the last stamp,
    // so the normal 15 s interval still gates the next observation.
    assert!(!q.due(t0 + Duration::from_millis(2500)));
}

#[test]
fn launch_window_zero_disables_the_burst() {
    let mut q = QosRelease::with_launch_window(
        Duration::from_secs(15),
        Duration::from_secs(15),
        Duration::from_secs(60),
        Duration::from_secs(3),
        Duration::from_secs(0),
    );
    let t0 = Instant::now();
    q.note_launch(t0);
    assert!(q.due(t0));
    assert!(
        !q.due(t0 + Duration::from_millis(1200)),
        "no window armed: the normal interval still gates"
    );
}

#[test]
fn reset_clears_the_armed_window() {
    let mut q = QosRelease::with_launch_window(
        Duration::from_secs(15),
        Duration::from_secs(15),
        Duration::from_secs(60),
        Duration::from_secs(3),
        Duration::from_secs(10),
    );
    let t0 = Instant::now();
    q.note_launch(t0);
    q.reset();
    assert!(q.due(t0));
    assert!(
        !q.due(t0 + Duration::from_millis(1200)),
        "a reset must not leave the 1 s cadence armed"
    );
}

#[test]
fn adaptive_gates_still_apply_during_the_launch_window() {
    let mut q = QosRelease::with_launch_window(
        Duration::from_secs(15),
        Duration::from_millis(1),
        Duration::from_secs(60),
        Duration::from_secs(3),
        Duration::from_secs(5),
    );
    let t0 = Instant::now();
    q.note_launch(t0);
    assert!(q.set_adaptive(true));
    q.reset(); // set_adaptive resets; keep the window armed like the runtime does
    q.note_launch(t0);
    let high = (1_248_000, 979_200);
    let desired = (576_000, 652_800);
    assert_eq!(
        q.observe(
            obs_adaptive(high, desired, Duration::from_secs(1), 38.3),
            t0
        ),
        Action::None,
        "a contended CPU keeps the boost even in the launch window"
    );
    assert_eq!(
        q.observe(
            obs_adaptive(high, desired, Duration::from_millis(500), 0.3),
            t0 + Duration::from_millis(1200)
        ),
        Action::None,
        "a recent touch keeps the boost even in the launch window"
    );
    assert_eq!(
        q.observe(
            obs_adaptive(high, desired, Duration::from_secs(3), 0.3),
            t0 + Duration::from_millis(2400)
        ),
        Action::Release,
        "quiet + low PSI inside the launch window releases at the 1 s cadence"
    );
}

#[test]
fn safe_mode_still_requires_its_grace_during_the_launch_window() {
    let mut q = QosRelease::with_launch_window(
        Duration::from_millis(10),
        Duration::from_millis(10),
        Duration::from_millis(2500),
        Duration::from_secs(3),
        Duration::from_secs(10),
    );
    let t0 = Instant::now();
    q.note_launch(t0);
    assert!(q.due(t0));
    assert_eq!(
        q.observe(obs((1_248_000, 979_200), (576_000, 652_800), true), t0),
        Action::None,
        "grace starts now"
    );
    assert!(q.due(t0 + Duration::from_millis(1200)));
    assert_eq!(
        q.observe(
            obs((1_248_000, 979_200), (576_000, 652_800), true),
            t0 + Duration::from_millis(1200)
        ),
        Action::None,
        "the safe grace still gates a launch-window release"
    );
    assert!(q.due(t0 + Duration::from_millis(2600)));
    assert_eq!(
        q.observe(
            obs((1_248_000, 979_200), (576_000, 652_800), true),
            t0 + Duration::from_millis(2600)
        ),
        Action::Release,
        "an unchanged high floor past the grace releases at the 1 s cadence"
    );
}
