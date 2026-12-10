//! Kernel compatibility: which cataloged nodes this kernel does not expose.
//!
//! The stock baseline and profile packs outlive kernels — a custom kernel
//! (e.g. a WALT rebuild) can drop legacy knobs like the
//! `kernel.sched_latency_ns` family. Plan and restore classify a missing
//! node as `locked` (skipped), so a delta is not an error, but it must be
//! visible to the user — and the core freq/governor surface must still
//! exist or the engine cannot do its job at all.

use crate::engine::apply::Store;
use serde_json::{json, Value};
use std::path::Path;

/// Nodes the engine cannot function without (the freq floor/cap model and
/// the governor switch). A missing core node fails the check critically.
const CORE_KEYS: &[&str] = &[
    "policy0.scaling_min_freq",
    "policy0.scaling_max_freq",
    "policy0.scaling_governor",
    "policy6.scaling_min_freq",
    "policy6.scaling_max_freq",
    "policy6.scaling_governor",
];

/// The universe of nodes the engine may ever write: the deployed profile
/// pack union plus the stock baseline. A missing node outside this set is
/// irrelevant (nothing would ever target it).
fn key_universe(state_dir: &Path) -> Vec<String> {
    let store = Store::new(state_dir);
    let mut keys: Vec<String> = store
        .load_profiles(None)
        .map(|f| {
            f.profiles
                .iter()
                .flat_map(|p| p.params.keys().cloned())
                .collect()
        })
        .unwrap_or_default();
    if let Ok(Some(stock)) = store.load_stock_strict() {
        keys.extend(stock.values.keys().cloned());
    }
    keys.sort();
    keys.dedup();
    keys
}

pub fn run(state_dir: &Path) -> (bool, Value) {
    let p = crate::engine::probe::probe();
    let keys = key_universe(state_dir);
    let missing: Vec<&str> = keys
        .iter()
        .filter(|k| !p.entries.get(k.as_str()).is_some_and(|e| e.exists))
        .map(|k| k.as_str())
        .collect();
    let core_missing: Vec<&str> = CORE_KEYS
        .iter()
        .copied()
        .filter(|k| !p.entries.get(*k).is_some_and(|e| e.exists))
        .collect();
    let core_ok = core_missing.is_empty();
    (
        core_ok,
        json!({
            "profile_keys": keys.len(),
            "missing": missing,
            "missing_count": missing.len(),
            "core_missing": core_missing,
            "hint": if core_ok {
                "missing nodes are skipped as locked by plan/restore; update profiles.json/stock if a node is gone for good"
            } else {
                "a core freq/governor node is missing: the engine cannot tune this kernel as shipped"
            },
        }),
    )
}
