use super::*;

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
    }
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
