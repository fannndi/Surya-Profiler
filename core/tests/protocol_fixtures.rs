//! Wire-contract golden files: every serialized event shape is checked in
//! under `core/tests/fixtures/protocol/`. A wire change now shows up as a
//! fixture diff (and fails the Kotlin fixture test that parses the same
//! files) instead of silently drifting past the app's parser.
//!
//! Scope: the cheap-to-construct events (the common decision/restore/alert
//! surface). The heavy insight/power/diag events keep their dedicated
//! Kotlin parse tests with hand-recorded samples.
//!
//! Regenerate after an INTENTIONAL wire change: `UPDATE_PROTOCOL_FIXTURES=1
//! cargo test --test protocol_fixtures`, review the diff, commit it.

use serde_json::to_string;
use std::fs;
use std::path::PathBuf;
use surya_profiler_core::daemon::{Event, ReleaseReport, Snapshot, StatEntry};

fn fixtures() -> Vec<(&'static str, Event)> {
    vec![
        (
            "hello",
            Event::Hello {
                version: 4,
                pid: 4242,
            },
        ),
        (
            "decision",
            Event::Decision {
                trigger: "periodic".into(),
                action: "apply".into(),
                profile: Some("game".into()),
                reason: Some("app".into()),
            },
        ),
        (
            "applied",
            Event::Applied {
                profile: "game".into(),
                reason: "app".into(),
                src_pkg: Some("com.example.game".into()),
                ok: true,
                applied: true,
                wrote: 3,
                verified: 3,
                failed: 0,
                error: None,
                ms: 143,
                settle_ms: 400,
            },
        ),
        (
            "state",
            Event::State {
                state: Snapshot {
                    screen_on: true,
                    locked: false,
                    multi_window: false,
                    second_window: Some("com.other".into()),
                    foreground: Some("com.example.game".into()),
                    active: Some("game".into()),
                    reason: Some("app".into()),
                    src_pkg: Some("com.example.game".into()),
                    scenario: Some("game".into()),
                },
            },
        ),
        (
            "restored",
            Event::Restored {
                ok: true,
                wrote: 13,
                verified: 13,
                failed: 0,
                release: ReleaseReport {
                    saver_ok: true,
                    input_suspend_ok: true,
                    thermal_ok: true,
                    dev_options_ok: true,
                    affinity_ok: true,
                    downscale_ok: true,
                    display_ok: true,
                    animation_ok: true,
                },
            },
        ),
        (
            "stats",
            Event::Stats {
                entries: vec![StatEntry {
                    t: 1_791_000_000,
                    from: Some("balance".into()),
                    to: "game".into(),
                    reason: "app".into(),
                    battery: Some(78),
                    temp_c: Some(38.5),
                }],
                heals_total: Some(2),
                heals_last_t: Some(1_791_000_100),
                heals_last_keys: Some(4),
            },
        ),
        (
            "alert",
            Event::Alert {
                kind: "temp".into(),
                title: "Device running hot".into(),
                body: "47.2 °C for 3 min".into(),
                notify: true,
            },
        ),
        (
            "error",
            Event::Error {
                msg: "base game saved; applies after screen off ends".into(),
            },
        ),
        ("pong", Event::Pong),
        ("bye", Event::Bye),
    ]
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/protocol")
}

fn wire(event: &Event) -> String {
    to_string(event).expect("event serializes")
}

#[test]
fn every_event_matches_its_wire_fixture() {
    let dir = fixture_dir();
    let update = std::env::var("UPDATE_PROTOCOL_FIXTURES").as_deref() == Ok("1");
    for (name, event) in fixtures() {
        let json = wire(&event);
        let path = dir.join(format!("{name}.json"));
        if update {
            fs::write(&path, format!("{json}\n")).unwrap();
            continue;
        }
        let expected = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("fixture {name}.json is missing ({e}); regenerate"));
        assert_eq!(
            expected.trim(),
            json,
            "wire shape of {name} changed — update the fixture and the Kotlin parser together"
        );
    }
    // The Kotlin fixture test must see the same set.
    let checked_in: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().into_string().unwrap();
            n.ends_with(".json")
                .then_some(n.trim_end_matches(".json").to_string())
        })
        .collect();
    let expected_names: Vec<String> = fixtures().iter().map(|(n, _)| (*n).to_string()).collect();
    assert_eq!(
        checked_in.len(),
        expected_names.len(),
        "fixture dir has extra/missing files: {checked_in:?}"
    );
}
