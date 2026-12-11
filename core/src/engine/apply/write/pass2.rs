//! Pass-2 re-plan, floor retry and apply orchestration.

use super::*;

pub fn apply_with_pass2(
    store: &Store,
    profile: &crate::engine::profile::Profile,
    reconcile: bool,
    profiles_override: Option<&std::path::Path>,
    big_cap_override: Option<u32>,
) -> Result<ApplyReport, String> {
    let p = probe::probe();
    ensure_stock(store, &p, profiles_override)?;
    let reconciled = if reconcile {
        Some(merged_profile(
            profile,
            store.load_stock_strict()?.map(|s| s.values),
        ))
    } else {
        None
    };
    let eff = reconciled.as_ref().unwrap_or(profile);
    let plan = build_plan_opts(
        eff,
        &p,
        reconcile,
        &store.load_state().written,
        big_cap_override,
    );
    let mut report = apply_plan(store, &plan, &p)?;

    let pass1_locked: std::collections::BTreeSet<String> =
        report.locked.iter().map(|l| l.key.clone()).collect();
    if report
        .locked
        .iter()
        .any(|l| l.reason.contains("node missing"))
    {
        let p2 = probe::probe();
        let plan2 = build_plan_opts(
            eff,
            &p2,
            reconcile,
            &store.load_state().written,
            big_cap_override,
        );
        if plan2.ok {
            let r2 = apply_plan(store, &plan2, &p2)?;
            // Aggregate only keys pass-2 actually re-wrote. A pass-2
            // "unchanged" is new information only for a key pass-1 had
            // locked; everything else was already counted in pass 1.
            let already: std::collections::BTreeSet<String> =
                report.results.iter().map(|r| r.key.clone()).collect();
            for r in &r2.results {
                if !already.contains(&r.key) {
                    report.results.push(r.clone());
                    if r.written {
                        report.wrote += 1;
                    }
                    if r.verified {
                        report.verified += 1;
                    }
                }
            }
            report.failed += r2
                .results
                .iter()
                .filter(|r| r.error.is_some() && !already.contains(&r.key))
                .count();
            report.unchanged += plan2
                .ops
                .iter()
                .filter(|o| {
                    matches!(o.status, OpStatus::Unchanged) && pass1_locked.contains(&o.key)
                })
                .count();
            report.locked = r2.locked; // fresh truth per key
            report.ok = report.ok && r2.ok;
            if r2.active.is_some() {
                report.active = r2.active;
            }
        }
    }

    // A wake/touch boost raises MIUI's effective min above a profile cap for
    // ~1–3 s. The cap is planned Locked (it cannot read back during the
    // boost); retry once after the boost decays so the profile is not left
    // without its cap until the 30 min watchdog.
    let plan_floor_locked = report
        .locked
        .iter()
        .any(|l| l.reason.contains("below live floor"));
    // The floor can also appear *after* planning: the cap write lands, the
    // kernel clamps it to a boosted min, and read-back is higher than the
    // wanted cap. This is the same transient class as a plan-time lock and
    // must get the floor retry too.
    let readback_floor_race = report.results.iter().any(|r| {
        if !r.key.ends_with(".scaling_max_freq") {
            return false;
        }
        let want = r.resolved.trim().parse::<i64>().ok();
        let got = r
            .error
            .as_deref()
            .and_then(crate::engine::apply::verify::readback_got);
        matches!((want, got), (Some(w), Some(g)) if g > w)
    });
    let floor_locked = plan_floor_locked || readback_floor_race;
    let retry_ms = floor_retry_ms();
    if floor_locked && retry_ms > 0 {
        std::thread::sleep(std::time::Duration::from_millis(retry_ms));
        let p3 = probe::probe();
        let plan3 = build_plan_opts(
            eff,
            &p3,
            reconcile,
            &store.load_state().written,
            big_cap_override,
        );
        if plan3.ok {
            let r3 = apply_plan(store, &plan3, &p3)?;
            if r3.ok {
                return Ok(r3);
            }
        }
    }
    Ok(report)
}

fn floor_retry_ms() -> u64 {
    std::env::var("SURYAPROFILER_FLOOR_RETRY_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3_500)
}
