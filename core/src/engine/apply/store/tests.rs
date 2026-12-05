//! Store tests.

use super::stock::boost_floor_active;
use super::*;
use crate::engine::testutil::tmpdir;

#[test]
fn json_writes_are_atomic_and_valid() {
    // write_json must leave a valid file and never leave .tmp leftovers
    let dir = tmpdir("atomic");
    let store = Store::new(&dir);
    let st = State {
        active: Some("game".into()),
        updated: 7,
        last_mode: "apply".into(),
        ..State::default()
    };
    store.save_state(&st).unwrap();
    assert_eq!(store.load_state().active.as_deref(), Some("game"));
    // no stray tmp files in the state dir
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map(|x| x == "tmp").unwrap_or(false))
        .collect();
    assert!(leftovers.is_empty(), "tmp leftovers: {leftovers:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn state_roundtrip() {
    let dir = tmpdir("state");
    let store = Store::new(&dir);
    assert!(store.load_state().active.is_none());
    store
        .save_state(&State {
            active: Some("game".into()),
            updated: 42,
            last_mode: "apply".into(),
            ..State::default()
        })
        .unwrap();
    let st = store.load_state();
    assert_eq!(st.active.as_deref(), Some("game"));
    assert_eq!(st.updated, 42);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn state_written_map_roundtrips() {
    let dir = tmpdir("state-written");
    let store = Store::new(&dir);
    let mut st = State {
        active: Some("game".into()),
        ..State::default()
    };
    st.written
        .insert("policy0.scaling_max_freq".into(), "1804800".into());
    store.save_state(&st).unwrap();
    let loaded = store.load_state();
    assert_eq!(
        loaded
            .written
            .get("policy0.scaling_max_freq")
            .map(String::as_str),
        Some("1804800")
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn embedded_profiles_load_without_file() {
    let dir = tmpdir("profiles");
    let store = Store::new(&dir);
    let p = store.load_profiles(None).unwrap();
    assert_eq!(p.profiles.len(), 4); // powersave, balance, game, sleep
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn override_profile_pack_is_loaded_verbatim() {
    let dir = tmpdir("profiles-override");
    let file = dir.join("custom-profiles.json");
    fs::write(
        &file,
        r#"{"schema":1,"profiles":[
            {"id":"custom","label":"Custom","params":{"vm.dirty_ratio":"10"}}
        ]}"#,
    )
    .unwrap();
    let store = Store::new(&dir);
    let p = store.load_profiles(Some(&file)).unwrap();
    assert_eq!(p.profiles.len(), 1);
    assert_eq!(p.profiles[0].id, "custom");
    assert_eq!(p.profiles[0].params["vm.dirty_ratio"], "10");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn boost_floor_detection_handles_per_cluster_values() {
    assert!(!boost_floor_active("0:0 1:0 6:0 7:0"));
    assert!(!boost_floor_active(""));
    assert!(!boost_floor_active("garbage"));
    assert!(boost_floor_active("0:1804800 6:2304000"));
    assert!(boost_floor_active("0:0 6:1843200"));
}
