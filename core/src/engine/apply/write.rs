//! Apply a validated plan: snapshot -> guarded writes -> read-back verify.

use super::store::{ensure_snapshot, ensure_stock, Store};

mod pass2;
pub use pass2::apply_with_pass2;

use super::verify::verified_readback;
use super::{now_secs, ApplyReport, LockedKey, WriteResult};
use crate::engine::catalog;
use crate::engine::plan::{build_plan_with_written, OpStatus, Plan, PlannedOp};
use crate::engine::probe::{self, ProbeData};

pub(super) fn write_one(op_path: &str, resolved: &str) -> Result<(), String> {
    catalog::guard_path(op_path)?;
    probe::write(op_path, resolved)
}

/// Pairs where the kernel enforces `second > first` on every write, and the
/// default (alphabetical) order writes `first` before `second`.
const KERNEL_SAFE_PAIRS: [(&str, &str); 3] = [
    ("kernel.sched_downmigrate", "kernel.sched_upmigrate"),
    (
        "kernel.sched_group_downmigrate",
        "kernel.sched_group_upmigrate",
    ),
    ("gpu.max_pwrlevel", "gpu.min_pwrlevel"),
];

/// Reorder items so every kernel-validated pair is written safely:
/// if `want_second > cur_first` write `second` first (then `second > first`
/// holds); otherwise `first` first (then `first < cur_second` holds, since
/// `want_first < want_second <= cur_first < cur_second`).
pub(super) fn ordered_pairs_with<T, K, W>(
    mut items: Vec<T>,
    key_of: K,
    want_of: W,
    current: impl Fn(&str) -> Option<i64>,
) -> Vec<T>
where
    K: Fn(&T) -> &str,
    W: Fn(&T) -> Option<i64>,
{
    for (first_key, second_key) in KERNEL_SAFE_PAIRS {
        let i_first = items.iter().position(|t| key_of(t) == first_key);
        let i_second = items.iter().position(|t| key_of(t) == second_key);
        if let (Some(f), Some(s)) = (i_first, i_second) {
            if f < s {
                let want_second = want_of(&items[s]).unwrap_or(0);
                let cur_first = current(first_key).unwrap_or(0);
                if want_second > cur_first {
                    let second = items.remove(s);
                    items.insert(f, second);
                }
            }
            // precondition: input lists `first` before `second` for each pair
            // (callers sort by write_rank then key). A reversed input is
            // already in the safe (second-first) order and needs no reorder.
        }
    }
    items
}

fn plan_ops_ordered<'a>(plan: &'a Plan, probe: &ProbeData) -> Vec<&'a PlannedOp> {
    ordered_pairs_with(
        plan.ops.iter().collect::<Vec<_>>(),
        |o| o.key.as_str(),
        |o| o.resolved.parse().ok(),
        |key| {
            probe
                .entries
                .get(key)
                .and_then(|e| e.value.clone())
                .and_then(|v| v.parse().ok())
        },
    )
}

/// Apply a validated plan: snapshot -> guarded writes -> read-back verify.
/// Returns the report; `report.ok == false` only when a real (non-transient)
/// mismatch or write error occurred.
pub fn apply_plan(store: &Store, plan: &Plan, probe: &ProbeData) -> Result<ApplyReport, String> {
    if !plan.ok {
        return Err(format!("plan rejected: {}", plan.errors.join("; ")));
    }
    let (_, snapshot_created) = ensure_snapshot(store, probe, &plan.ops)?;

    let mut report = ApplyReport {
        mode: "apply".into(),
        profile: Some(plan.profile_id.clone()),
        wrote: 0,
        unchanged: 0,
        verified: 0,
        failed: 0,
        locked: Vec::new(),
        results: Vec::new(),
        errors: Vec::new(),
        ok: true,
        snapshot_created,
        active: Some(plan.profile_id.clone()),
    };

    for op in &plan_ops_ordered(plan, probe) {
        match &op.status {
            OpStatus::Locked(reason) => {
                report.locked.push(LockedKey {
                    key: op.key.clone(),
                    reason: reason.clone(),
                });
                continue;
            }
            OpStatus::Unchanged => {
                report.unchanged += 1;
                continue;
            }
            OpStatus::Ok => {}
        }

        let mut res = WriteResult {
            key: op.key.clone(),
            path: op.path.clone(),
            resolved: op.resolved.clone(),
            before: op.current.clone(),
            written: false,
            verified: false,
            error: None,
        };
        match write_one(&op.path, &op.resolved) {
            Ok(()) => {
                res.written = true;
                report.wrote += 1;
                let (ok, err) = verified_readback(&op.key, &op.path, &op.resolved);
                if ok {
                    res.verified = true;
                    report.verified += 1;
                } else {
                    res.error = err;
                    report.failed += 1;
                    report.ok = false;
                }
            }
            Err(e) => {
                // The node exists but the kernel/SELinux rejected this value
                // on this device (read-only file, value range, avc denial).
                // Report as LOCKED — never silently skipped, never a hard
                // failure: the rest of the profile applied fine.
                report.locked.push(LockedKey {
                    key: op.key.clone(),
                    reason: format!("write rejected: {e}"),
                });
            }
        }
        if res.written {
            report.results.push(res);
        }
    }

    let mut st = store.load_state();
    for res in &report.results {
        if res.verified {
            st.written.insert(res.key.clone(), res.resolved.clone());
        }
    }
    // An all-locked plan on a real device did not apply anything. Do not
    // mark the profile active; the CLI must not exit 0 for a profile whose
    // every write was rejected. Host simulations (fake root) keep the
    // documented all-missing success, matching EngineApplier's rule.
    let host_sim_ok = probe::allow_env_overrides()
        && report.failed == 0
        && !report
            .locked
            .iter()
            .any(|l| l.reason.starts_with("write rejected"));
    let applied = report.wrote > 0 || report.unchanged > 0 || plan.ops.is_empty() || host_sim_ok;
    if !applied && !probe::allow_env_overrides() && report.failed == 0 {
        report.ok = false;
    }
    if report.failed == 0 && applied {
        st.active = Some(plan.profile_id.clone());
        st.updated = now_secs();
        st.last_mode = "apply".into();
        store.save_state(&st)?;
    } else {
        // A partial apply can still have written a cap/floor. Persisting the
        // verified values lets the next plan raise/lower them again instead
        // of mistaking them for an external thermal/QoS clamp.
        let _ = store.save_state(&st);
        report.active = st.active;
    }
    Ok(report)
}

/// Apply a profile, then run the automatic pass-2 when the first pass hit
/// nodes that were missing under the previous governor/scheduler: switching
/// `scaling_governor` materializes `policyN/schedutil/*`, switching
/// `io.scheduler` materializes `queue/iosched/*` (cfq tunables).
/// Active profile params + the persistent stock value for every union key
/// the profile does not set (reconcile pass: heals leftover values from an
/// earlier profile / a crashed apply / MIUI races).
fn merged_profile(
    base: &crate::engine::profile::Profile,
    stock: Option<std::collections::BTreeMap<String, super::SnapValue>>,
) -> crate::engine::profile::Profile {
    let mut params = base.params.clone();
    if let Some(stock) = stock {
        for (k, v) in stock {
            if params.contains_key(&k) || v.value.is_empty() {
                continue;
            }
            // A stock file outlives catalog edits. Never inject a key that
            // is no longer writable: an unknown/forbidden key would make the
            // whole reconcile plan void (`plan.errors`) and every apply fail.
            let Some(entry) = catalog::find(&k) else {
                continue;
            };
            if catalog::guard_path(entry.path).is_err() {
                continue;
            }
            params.insert(k, v.value);
        }
    }
    crate::engine::profile::Profile {
        id: base.id.clone(),
        label: base.label.clone(),
        desc: base.desc.clone(),
        short: base.short.clone(),
        hidden: base.hidden,
        params,
    }
}

#[cfg(test)]
mod tests;
