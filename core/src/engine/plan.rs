//! Plan model + build_plan: profile + probe -> ordered, validated plan.
//!
//! Responsibility: per-key status (Ok/Unchanged/Locked), kernel-invariant
//! pair checks, write ordering; hard-fail on unknown/forbidden keys.
//! Non-goals: touching the device (`apply` owns writes).

use crate::engine::catalog::{self, Kind, Tier};
use crate::engine::probe::ProbeData;
use crate::engine::profile::Profile;
use crate::engine::readback::{readback_matches, readback_matches_exact};
use crate::engine::validate::validate_value;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum OpStatus {
    /// Will be written (differs from current).
    Ok,
    /// Already the wanted value.
    Unchanged,
    /// Cannot apply: node missing or value invalid on this device.
    Locked(String),
}

#[derive(Debug, Clone, Serialize)]
pub struct PlannedOp {
    pub key: String,
    pub path: String,
    pub tier: Tier,
    pub wanted: String,
    /// Wanted after clamping/validation (e.g. nearest OPP).
    pub resolved: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    pub status: OpStatus,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub profile_id: String,
    pub label: String,
    pub ops: Vec<PlannedOp>,
    /// Keys rejected as unknown/forbidden — non-empty means the plan is void.
    pub errors: Vec<String>,
    pub ok: bool,
}

mod freq;

use freq::freq_shift_is_ours;
pub use freq::write_rank;

/// Plan builder with the engine's last verified writes.
///
/// `written` distinguishes a frequency cap/floor this engine wrote earlier
/// from one an external writer (thermal cooling, MIUI QoS) lowered. A
/// stricter external cap still wins; a cap the engine itself set is raised
/// again when a new profile asks for a higher one.
pub fn build_plan_with_written(
    profile: &Profile,
    probe: &ProbeData,
    exact_freq: bool,
    written: &BTreeMap<String, String>,
) -> Plan {
    build_plan_opts(profile, probe, exact_freq, written, None)
}

/// Plan builder with an optional thermal-anticipation override for
/// `policy6.scaling_max_freq`. The override must be a real OPP value
/// (the caller picks it from the policy table); everything else resolves
/// from the profile pack exactly as before.
pub fn build_plan_opts(
    profile: &Profile,
    probe: &ProbeData,
    exact_freq: bool,
    written: &BTreeMap<String, String>,
    big_cap_override: Option<u32>,
) -> Plan {
    let mut errors = Vec::new();
    let mut ops = Vec::new();

    for (key, wanted) in &profile.params {
        let mut wanted = wanted.clone();
        if key == "policy6.scaling_max_freq" {
            if let Some(cap) = big_cap_override {
                wanted = cap.to_string();
            }
        }
        let e = match catalog::find(key) {
            Some(e) => e,
            None => {
                // Distinguish "unknown typo" from "known framework key".
                let hint = if catalog::FORBIDDEN_KEYS.contains(&key.as_str()) {
                    "FORBIDDEN: owned by the MIUI framework"
                } else {
                    "unknown key (not in catalog)"
                };
                errors.push(format!("{key}: {hint}"));
                continue;
            }
        };
        if let Err(msg) = catalog::guard_path(e.path) {
            errors.push(format!("{key}: {msg}"));
            continue;
        }

        let state = probe.entries.get(key);
        let exists = state.map(|s| s.exists).unwrap_or(false);
        let current = state.and_then(|s| s.value.clone());

        let (resolved, problem) = if !exists {
            (
                wanted.clone(),
                Some("node missing on this device".to_string()),
            )
        } else {
            // core_ctl.min_cpus is clamped against max_cpus; use the value
            // this profile plans to write, not the previous profile's live
            // cap (sleep leaves 2, wake to game must still reach 6/6).
            let planned_max = (e.kind == Kind::MinCpus)
                .then(|| {
                    profile
                        .params
                        .get(&format!("{}.core_ctl.max_cpus", e.scope))
                        .and_then(|v| v.trim().parse::<i64>().ok())
                        .filter(|v| *v >= 0)
                })
                .flatten();
            validate_value(e, &wanted, probe, planned_max)
        };

        // A frequency cap/floor is allowed to be "stricter than requested"
        // because thermal cooling or the perf HAL QoS may own it. That rule
        // must not swallow a change the engine itself made: when the live
        // value is exactly our last verified write, a new profile may raise
        // (FreqMax) or lower (FreqMin) it again.
        //
        // Two extra cases are needed for MIUI's interaction-scoped QoS:
        // - FreqMin: a higher live floor masks the profile floor, but the
        //   kernel keeps the requested policy min underneath and restores it
        //   when the QoS releases. Stage that value once, then stop writing
        //   (otherwise every plan would fight the active boost).
        // - FreqMax: an MIUI boost clamps the live cap up to the floor. That
        //   is not a stricter external cap, so a cap that rose above our last
        //   write must be restored; a cap below our last write is thermal and
        //   still wins.
        let live_min = key
            .strip_suffix(".scaling_max_freq")
            .and_then(|scope| probe.entries.get(&format!("{scope}.scaling_min_freq")))
            .and_then(|s| s.value.as_deref());
        let engine_owns_shift = matches!(e.kind, Kind::FreqMax | Kind::FreqMin)
            && freq_shift_is_ours(
                e.kind,
                key,
                current.as_deref(),
                &resolved,
                written,
                live_min,
            );

        let status = match problem {
            Some(msg) => OpStatus::Locked(msg),
            None if engine_owns_shift => OpStatus::Ok,
            None => match &current {
                Some(cur) if exact_freq => {
                    if readback_matches_exact(e.kind, &resolved, cur) {
                        OpStatus::Unchanged
                    } else {
                        OpStatus::Ok
                    }
                }
                Some(cur) if readback_matches(e.kind, &resolved, cur) => OpStatus::Unchanged,
                _ => OpStatus::Ok,
            },
        };

        ops.push(PlannedOp {
            key: key.clone(),
            path: e.path.to_string(),
            tier: e.tier,
            wanted: wanted.clone(),
            resolved,
            current,
            status,
        });
    }

    // A profile/custom pack can request a floor above its own cap. OPP
    // rounding is directional (cap rounds down, floor rounds up), so values
    // that looked ordered can invert after resolution. Lock the floor; the
    // cap is still writable and the kernel would clamp the floor anyway.
    for scope in ["policy0", "policy6"] {
        let max_key = format!("{scope}.scaling_max_freq");
        let min_key = format!("{scope}.scaling_min_freq");
        let get = |key: &str| {
            ops.iter()
                .find(|o| o.key == key)
                .and_then(|o| o.resolved.trim().parse::<u64>().ok())
        };
        if let (Some(min), Some(max)) = (get(&min_key), get(&max_key)) {
            if min > max {
                if let Some(op) = ops.iter_mut().find(|o| o.key == min_key) {
                    op.status = OpStatus::Locked(format!(
                        "min {min} > resolved max {max}; raise the cap or lower the floor"
                    ));
                }
            }
        }
    }

    // Kernel invariant: sched_downmigrate < sched_upmigrate (validated by
    // the kernel on every write, EINVAL otherwise). Both are free params in
    // a profile? enforce the pair before anything reaches the device.
    if let (Some(up), Some(down)) = (
        profile.params.get("kernel.sched_upmigrate"),
        profile.params.get("kernel.sched_downmigrate"),
    ) {
        match (up.trim().parse::<i64>(), down.trim().parse::<i64>()) {
            (Ok(u), Ok(d)) if d < u => {}
            (Ok(u), Ok(d)) => errors.push(format!(
                "kernel.sched pair invalid: downmigrate ({d}) must be < upmigrate ({u})"
            )),
            _ => {} // non-numeric values get caught by per-key validation
        }
    }

    // WALT group migration pair (pct values): sysctl.c registers
    // sched_group_upmigrate with min = downmigrate (extra1) and
    // sched_group_downmigrate with max = upmigrate (extra2) — the kernel
    // rejects down > up, equality is legal (999/999 is a real MIUI branch).
    if let (Some(up), Some(down)) = (
        profile.params.get("kernel.sched_group_upmigrate"),
        profile.params.get("kernel.sched_group_downmigrate"),
    ) {
        match (up.trim().parse::<i64>(), down.trim().parse::<i64>()) {
            (Ok(u), Ok(d)) if d <= u => {}
            (Ok(u), Ok(d)) => errors.push(format!(
                "kernel.sched_group pair invalid: downmigrate ({d}) must be <= upmigrate ({u})"
            )),
            _ => {} // non-numeric values get caught by per-key validation
        }
    }

    // GPU pwrlevel invariant: max_pwrlevel <= min_pwrlevel — the kgsl driver
    // silently clamps `level > min_pwrlevel` to min (kgsl_pwrctrl.c:692),
    // equality is legal (single allowed level).
    if let (Some(maxl), Some(minl)) = (
        profile.params.get("gpu.max_pwrlevel"),
        profile.params.get("gpu.min_pwrlevel"),
    ) {
        match (maxl.trim().parse::<i64>(), minl.trim().parse::<i64>()) {
            (Ok(mx), Ok(mn)) if mx <= mn => {}
            (Ok(mx), Ok(mn)) => errors.push(format!(
                "gpu pwrlevel pair invalid: min_pwrlevel ({mn}) must be >= max_pwrlevel ({mx}) — kgsl would clamp"
            )),
            _ => {}
        }
    }

    ops.sort_by(|a, b| {
        write_rank(&a.key)
            .cmp(&write_rank(&b.key))
            .then(a.key.cmp(&b.key))
    });

    Plan {
        profile_id: profile.id.clone(),
        label: profile.label.clone(),
        ok: errors.is_empty(),
        ops,
        errors,
    }
}

#[cfg(test)]
mod tests;
