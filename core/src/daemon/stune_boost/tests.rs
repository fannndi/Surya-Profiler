use super::*;
use crate::daemon::input;
use std::time::Instant;

const MS: u64 = 50;

#[test]
fn the_first_read_is_a_baseline_not_a_touch() {
    let mut st = StuneBoost::new(10);
    let t0 = Instant::now();
    assert_eq!(
        st.observe(Some(100), true, t0),
        Action::None,
        "the worker may start long after the last real touch"
    );
    assert_eq!(
        st.observe(Some(140), true, t0 + Duration::from_millis(MS)),
        Action::Engage(10),
        "an IRQ change starts the episode"
    );
    assert!(st.engaged());
    assert_eq!(
        st.observe(Some(160), true, t0 + Duration::from_millis(2 * MS)),
        Action::None,
        "no repeated engages inside one episode"
    );
}

#[test]
fn releases_after_the_quiet_window_and_stays_released() {
    let mut st = StuneBoost::new(10);
    let t0 = Instant::now();
    st.observe(Some(100), true, t0);
    st.observe(Some(140), true, t0 + Duration::from_millis(MS));
    // Inside the 3 s quiet window the episode stays engaged.
    assert_eq!(
        st.observe(Some(140), true, t0 + Duration::from_secs(2)),
        Action::None
    );
    assert_eq!(
        st.observe(Some(140), true, t0 + Duration::from_millis(MS + 3_100)),
        Action::Release,
        "3 s without a count change releases the pack value"
    );
    assert!(!st.engaged());
    assert_eq!(
        st.observe(Some(140), true, t0 + Duration::from_secs(4)),
        Action::None,
        "no release rewrite after the episode closed"
    );
}

#[test]
fn disallowed_guard_releases_immediately() {
    let mut st = StuneBoost::new(10);
    let t0 = Instant::now();
    st.observe(Some(100), true, t0);
    st.observe(Some(140), true, t0 + Duration::from_millis(MS));
    assert!(st.engaged());
    assert_eq!(
        st.observe(Some(160), false, t0 + Duration::from_millis(2 * MS)),
        Action::Release,
        "a guard flip (screen off / game / thermal) drops the boost now"
    );
    assert!(!st.engaged());
}

#[test]
fn a_lost_touch_signal_fails_closed() {
    let mut st = StuneBoost::new(10);
    let t0 = Instant::now();
    st.observe(Some(100), true, t0);
    st.observe(Some(140), true, t0 + Duration::from_millis(MS));
    assert!(st.engaged());
    assert_eq!(
        st.observe(None, true, t0 + Duration::from_millis(2 * MS)),
        Action::Release,
        "a missing /proc/interrupts signal must not leave the boost on"
    );
    assert!(!st.engaged());
    // The recovered read re-baselines first; only a later change engages.
    assert_eq!(
        st.observe(Some(200), true, t0 + Duration::from_millis(3 * MS)),
        Action::None
    );
    assert_eq!(
        st.observe(Some(240), true, t0 + Duration::from_millis(4 * MS)),
        Action::Engage(10),
        "a fresh count change starts a new episode"
    );
}

#[test]
fn a_blocked_engage_is_not_retried_until_the_next_episode() {
    let mut st = StuneBoost::new(10);
    let t0 = Instant::now();
    st.observe(Some(100), true, t0);
    assert_eq!(
        st.observe(Some(140), true, t0 + Duration::from_millis(MS)),
        Action::Engage(10)
    );
    // MIUI's own boost was live: the glue abandons the optimistic engage.
    st.abandon();
    assert!(!st.engaged());
    assert_eq!(
        st.observe(Some(160), true, t0 + Duration::from_millis(2 * MS)),
        Action::None,
        "still inside the episode: no retry"
    );
    assert_eq!(
        st.observe(Some(160), true, t0 + Duration::from_secs(2)),
        Action::None,
        "no count change keeps the episode's clock running"
    );
    assert_eq!(
        st.observe(Some(160), true, t0 + Duration::from_millis(MS + 3_400)),
        Action::None,
        "the quiet gap closes the episode (no release: never engaged)"
    );
    assert_eq!(
        st.observe(Some(200), true, t0 + Duration::from_secs(4)),
        Action::Engage(10),
        "the next touch episode gets a fresh engagement attempt"
    );
}

#[test]
fn quiet_is_three_seconds_like_the_qos_release() {
    assert_eq!(QUIET, Duration::from_secs(3));
}

#[test]
fn the_touch_parser_still_feeds_the_signal() {
    // The IRQ line the worker depends on parses on this kernel's layout.
    let text = "           CPU0       CPU1       CPU2       CPU3       CPU4       CPU5       CPU6       CPU7\n\
                249:      12345         44         11         22         33         44         55         66     msmgpio-dc  9  Edge      NVT-ts\n";
    assert_eq!(
        input::parse_touch_count(text),
        Some(12345 + 44 + 11 + 22 + 33 + 44 + 55 + 66)
    );
}
