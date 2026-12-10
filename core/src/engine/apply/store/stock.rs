//! First-write stock capture (restore baseline).

use super::*;

/// Snapshot originals for every key we are about to touch (first write wins:
/// the earliest value is the stock one and is never overwritten).
/// Seed/extend the persistent `stock.json` with every profile-union key.
/// Fallback chain when a key is missing: existing `stock.json` value ->
/// legacy `snapshot.json` value -> live device value (post-boot MIUI stock).
/// The device file for union keys that never appeared is only useful on a
/// clean boot (sysfs resets at boot); the installer's stock.json is seeded
/// right after the first `apply` on a v0.11 device.
pub fn ensure_stock(
    store: &Store,
    probe: &ProbeData,
    override_path: Option<&std::path::Path>,
) -> Result<(), String> {
    let profiles = store.load_profiles(override_path)?;
    let mut keys: Vec<&str> = profiles
        .profiles
        .iter()
        .flat_map(|p| p.params.keys().map(|k| k.as_str()))
        .collect();
    keys.sort_unstable();
    keys.dedup();

    // Snapshot baseline: prefer the existing stock.json, else migrate the
    // legacy session snapshot (pre-v0.11 devices). Both are strict: a corrupt
    // restore point must fail the apply, not silently capture tuned values.
    let stock = store.load_stock_strict()?;
    // `snapshot.json` is legacy; once `stock.json` exists it is not a
    // restore source. A corrupt legacy file must not block every apply.
    let legacy = match store.load_snapshot_strict() {
        Ok(v) => v,
        Err(e) if stock.is_some() => {
            crate::logging::write(
                crate::logging::Level::Warn,
                "apply",
                &format!("legacy snapshot.json ignored ({e}); stock.json is authoritative"),
            );
            None
        }
        Err(e) => return Err(e),
    };
    let created = stock
        .as_ref()
        .or(legacy.as_ref())
        .map(|s| s.created)
        .unwrap_or_else(now_secs);
    let device = stock
        .as_ref()
        .or(legacy.as_ref())
        .map(|s| s.device.clone())
        .unwrap_or_else(|| probe.device.device.clone());
    // The very first capture can land inside MIUI's wake/launch boost.
    // Wait (bounded) for the interaction-scoped floor to decay so
    // scaling_min_freq is stored at real stock, not at 1.6/1.8 GHz.
    let fresh = stock.is_none() && legacy.is_none();
    if fresh && keys.iter().any(|k| k.ends_with(".scaling_min_freq")) {
        wait_for_floor_quiescence()?;
    }
    let mut snap = stock.unwrap_or_else(|| Snapshot {
        created,
        device,
        values: BTreeMap::new(),
    });
    let mut changed = false;
    for key in keys {
        // Refill a previously-empty capture (e.g. cfq tunables captured while
        // the deadline elevator was active — the node didn't exist then).
        if snap
            .values
            .get(key)
            .map(|v| !v.value.is_empty())
            .unwrap_or(false)
        {
            continue;
        }
        // Legacy per-key fallback before touching the live device.
        if let Some(v) = legacy
            .as_ref()
            .and_then(|s| s.values.get(key))
            .filter(|v| !v.value.is_empty())
        {
            snap.values.insert(key.to_owned(), v.clone());
            changed = true;
            continue;
        }
        let Some(entry) = catalog::find(key) else {
            continue;
        };
        let value = normalize_snapshot(entry.kind, &probe::read(entry.path).unwrap_or_default());
        if value.is_empty() {
            // Node unavailable right now (elevator/governor-dependent): skip,
            // a later apply re-captures. Never store an empty "stock".
            continue;
        }
        snap.values.insert(
            key.to_owned(),
            SnapValue {
                path: entry.path.to_owned(),
                value,
            },
        );
        changed = true;
    }
    if changed {
        store.save_stock(&snap)?;
    }
    Ok(())
}

/// `/sys/module/msm_performance/parameters/cpu_min_freq` is read-only here:
/// MIUI raises it during a wake/launch boost and the kernel clamps
/// `scaling_min_freq` to the same value.
const MSM_CPU_MIN: &str = "/sys/module/msm_performance/parameters/cpu_min_freq";

/// Per-cluster boost floors (`0:1804800 6:2304000`); all zero = no boost.
pub(super) fn boost_floor_active(text: &str) -> bool {
    text.split_whitespace().any(|tok| {
        tok.split_once(':')
            .and_then(|(_, v)| v.trim().parse::<u64>().ok())
            .is_some_and(|v| v > 0)
    })
}

/// Bounded wait for the first stock capture. Never writes the node; if it is
/// missing/unreadable there is nothing to wait for.
///
/// MIUI's app-launch boost holds the floor for ~40 s (AGENTS rule 1), so the
/// old 5 s budget could expire mid-boost and store 1.6/1.8 GHz as stock —
/// permanently corrupting the Service OFF restore (rule 9). The budget is
/// therefore one launch boost long, and a still-boosted floor fails the
/// capture closed: the first apply retries on a later sync instead of
/// recording a boosted floor as the user's stock.
fn wait_for_floor_quiescence() -> Result<(), String> {
    const FAST_MS: u64 = 5_000; // wake boost (3–10 s)
    const FAST_STEP_MS: u64 = 250;
    const TOTAL_MS: u64 = 45_000; // launch boost (~40 s)
    const STEP_MS: u64 = 1_000;
    let mut waited = 0;
    while waited < FAST_MS {
        let Some(text) = probe::read(MSM_CPU_MIN) else {
            return Ok(());
        };
        if !boost_floor_active(&text) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(FAST_STEP_MS));
        waited += FAST_STEP_MS;
    }
    while waited < TOTAL_MS {
        let Some(text) = probe::read(MSM_CPU_MIN) else {
            return Ok(());
        };
        if !boost_floor_active(&text) {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(STEP_MS));
        waited += STEP_MS;
        if waited % 10_000 == 0 {
            crate::logging::write(
                crate::logging::Level::Info,
                "apply",
                &format!("stock capture: MIUI floor still boosted after {waited} ms; waiting"),
            );
        }
    }
    Err(
        "stock capture: MIUI floor still boosted after 45 s; deferring the first apply \
         (a captured boost floor would corrupt the stock restore)"
            .into(),
    )
}
