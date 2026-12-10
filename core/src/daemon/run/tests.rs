//! Unit tests for the startup fail-closed rules.

use super::startup::startup_active;
use crate::daemon::test_util::tmpdir;
use crate::daemon::Publisher;
use crate::engine::apply::{State, Store};

#[test]
fn corrupt_state_schedules_the_startup_restore() {
    // AGENTS rule 9: a corrupt state.json must fail closed by scheduling the
    // stock restore; the lenient reader would report `active: None` and skip
    // it, leaving the device tuned until the next enable.
    let dir = tmpdir("run-corrupt-state");
    std::fs::write(dir.join("state.json"), "{not json").unwrap();
    let active = startup_active(&Store::new(&dir), &Publisher::new());
    assert_eq!(active.as_deref(), Some("<corrupt>"));
}

#[test]
fn missing_or_valid_state_does_not_schedule_a_restore() {
    let dir = tmpdir("run-clean-state");
    let store = Store::new(&dir);
    let publisher = Publisher::new();

    // Missing file: nothing was active before the crash.
    assert!(startup_active(&store, &publisher).is_none());

    // A valid state with an active profile is carried through verbatim.
    store
        .save_state(&State {
            active: Some("game".into()),
            ..State::default()
        })
        .unwrap();
    assert_eq!(startup_active(&store, &publisher).as_deref(), Some("game"));
}
