//! profile unit tests (split from profile.rs).

use super::*;
use crate::engine::catalog;

#[test]
fn embedded_profiles_parse_and_validate_shape() {
    let json = include_str!("../../../profiles.json");
    let file = parse_profiles(json).expect("bundled profiles.json must parse");
    assert_eq!(file.profiles.len(), 4);
    let ids: Vec<&str> = file.profiles.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["powersave", "balance", "game", "sleep"]);
    // every key of every profile must exist in the catalog
    for prof in &file.profiles {
        for key in prof.params.keys() {
            assert!(
                catalog::find(key).is_some(),
                "{}: unknown key {key}",
                prof.id
            );
        }
        // Every shipped profile owns both per-policy floors. A cap without
        // its floor would leave the previous profile's floor behind.
        for scope in ["policy0", "policy6"] {
            assert!(
                prof.params
                    .contains_key(&format!("{scope}.scaling_min_freq")),
                "{}: missing {scope}.scaling_min_freq",
                prof.id
            );
        }
    }
}

#[test]
fn cap_without_its_policy_floor_is_rejected() {
    let json = r#"{"schema":1,"profiles":[
        {"id":"x","label":"X","params":{"policy0.scaling_max_freq":"1804800"}}
    ]}"#;
    let err = parse_profiles(json).expect_err("cap without floor must fail");
    assert!(err.contains("policy0.scaling_min_freq"), "{err}");
}

#[test]
fn cap_with_its_policy_floor_is_accepted() {
    let json = r#"{"schema":1,"profiles":[
        {"id":"x","label":"X","params":{
            "policy0.scaling_max_freq":"1804800",
            "policy0.scaling_min_freq":"576000"
        }}
    ]}"#;
    let file = parse_profiles(json).expect("matching pair must parse");
    assert_eq!(file.profiles[0].id, "x");
}

#[test]
fn embedded_profiles_do_not_fight_the_network_stack() {
    // ConnectivityService + netd rewrite tcp buffers from the carrier's
    // LinkProperties.TcpBufferSizes on network re-apply (observed across
    // display-off cycles, 2026-10-07). The network stack owns these nodes;
    // profiles must not ship values for them.
    let json = include_str!("../../../profiles.json");
    let file = parse_profiles(json).expect("parse");
    for p in &file.profiles {
        for k in ["net.tcp_rmem", "net.tcp_wmem"] {
            assert!(
                !p.params.contains_key(k),
                "profile {} must not tune {k} (ConnectivityService+netd own it)",
                p.id
            );
        }
    }
}
