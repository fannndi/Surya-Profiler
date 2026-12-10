//! Frequency shift ownership rules and write ordering.
//!
//! Split from `plan.rs` to keep the planner under the file-size cap.

use crate::engine::catalog::Kind;
use std::collections::BTreeMap;

/// Ordering of writes: framework-safety first (sysctls), CPU governor/freq
/// last (most impactful; max before min so a raise never reads a stale cap).
pub fn write_rank(key: &str) -> u8 {
    if key.starts_with("vm.") {
        10
    } else if key.starts_with("net.") {
        20
    } else if key.starts_with("kernel.") {
        30
    } else if key == "io.scheduler" {
        // Switching the elevator materializes queue/iosched/*; the owner
        // must be written before its dependent tunables.
        45
    } else if key.starts_with("io.") {
        50
    } else if key.starts_with("gpu.") {
        60
    } else if key.starts_with("cpuset.") {
        70
    } else if key.starts_with("stune.") {
        80
    } else if key.contains(".core_ctl.") {
        90
    } else if key.ends_with(".scaling_governor") {
        // The governor materializes its own tunables (schedutil/*); switch it
        // before writing those nodes, in both directions.
        95
    } else if key.contains(".schedutil.") {
        100
    } else if key.ends_with(".scaling_max_freq") {
        120
    } else if key.ends_with(".scaling_min_freq") {
        130
    } else {
        140
    }
}

/// Whether a live freq value should be rewritten to `resolved` even though
/// the generic read-back rules would accept it as "external wins".
///
/// `written` is the engine's last verified write for this key. The rules are
/// deliberately one-shot where the value is masked by MIUI QoS: after the
/// engine stages a floor once, the value is trusted to be latent under the
/// floor and a routine plan must not rewrite it every tick.
pub(super) fn freq_shift_is_ours(
    kind: Kind,
    key: &str,
    current: Option<&str>,
    resolved: &str,
    written: &BTreeMap<String, String>,
    live_min: Option<&str>,
) -> bool {
    let Some(cur) = current.map(str::trim) else {
        return false;
    };
    let want = resolved.trim();
    if cur == want {
        return false;
    }
    let prev = written.get(key).map(|s| s.trim());
    match kind {
        Kind::FreqMax => {
            // No last write: a cap exactly equal to the live floor is the
            // kernel's floor clamp, not an external cap. Allow one restore.
            // With a last write: a cap above it was raised by MIUI/the floor
            // (or a previous profile's looser cap); restore to the profile
            // value. A cap below it is thermal/QoS and still wins.
            // Compare numerically: kHz strings of different digit counts
            // order lexicographically wrong ("979200" >= "1708800"), which
            // would make a sub-1 MHz thermal cap look like ours to restore.
            // A non-numeric live value is never classified as ours.
            prev.is_some_and(|p| {
                matches!(
                    (cur.parse::<u64>(), p.parse::<u64>()),
                    (Ok(cur_khz), Ok(prev_khz)) if cur_khz >= prev_khz
                )
            }) || (prev.is_none() && live_min.is_some_and(|m| cur == m.trim()))
        }
        Kind::FreqMin => {
            // A higher live floor is MIUI QoS. Stage the requested policy
            // floor once; after `written` holds it, stop rewriting (the QoS
            // release exposes it by itself). A lower live floor is drift and
            // is always rewritten.
            prev.is_some_and(|p| cur == p) || prev != Some(want)
        }
        _ => false,
    }
}
