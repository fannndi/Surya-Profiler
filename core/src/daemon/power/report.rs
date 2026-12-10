//! Read-only efficiency digest over the persisted power history.
//!
//! `power` (the app card) answers "what is happening right now"; this module
//! answers "how much did a day actually cost": screen-on vs screen-off
//! energy, charging energy, per-profile and per-package usage minutes and
//! the peaks inside the window. It reads the closed one-minute buckets and
//! computes energy from the time-weighted averages
//! (`avg_ua × avg_uv × dur_ms`), so in-progress cumulative `energy_mwh`
//! segment bookkeeping is deliberately not consulted.
//!
//! Sign convention (device-specific, see AGENTS rule 16): negative
//! `current_ua` = charging. Discharge energy is summed by screen state;
//! charging energy is summed by magnitude and never attributed to a
//! screen/profile/package.
//!
//! Bucket `screen_on`/`pkg`/`profile` are the dominant value of the minute,
//! so mixed minutes attribute their whole energy to the dominant side; with
//! one-minute buckets this is the same approximation the Power card makes.

use super::store;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

pub use super::model::DEFAULT_WINDOW_S;

/// One UTC calendar day inside the window.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct DayRow {
    pub day: String,
    /// Discharge energy with the screen on (mWh).
    pub on_mwh: f64,
    /// Discharge energy with the screen off (mWh).
    pub off_mwh: f64,
    /// Magnitude of the charging energy (mWh).
    pub charge_mwh: f64,
    pub on_min: u64,
    pub off_min: u64,
    /// Duration-weighted mean of the bucket average temperatures (screen-on).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_temp_c: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_temp_c: Option<f32>,
}

/// Energy + represented time for one profile or package (screen-on only for
/// packages; profiles include screen-off rows).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct UseRow {
    pub key: String,
    pub mwh: f64,
    pub min: u64,
}

/// The digest itself. Totals cover the whole window; `days` splits it by
/// UTC calendar day (ascending).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PowerReport {
    pub window_s: u64,
    pub on_mwh: f64,
    pub off_mwh: f64,
    pub charge_mwh: f64,
    pub on_min: u64,
    pub off_min: u64,
    /// Mean discharge power while the screen was on (W).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_w_on: Option<f64>,
    /// Mean discharge power while the screen was off (W).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub avg_w_off: Option<f64>,
    /// Highest bucket-average discharge power in the window (W).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_w: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peak_temp_c: Option<f32>,
    pub samples: u64,
    pub days: Vec<DayRow>,
    pub by_profile: Vec<UseRow>,
    /// Top five screen-on packages by discharge energy.
    pub by_package: Vec<UseRow>,
}

/// Bucket-average power in W (discharge positive, charging negative).
fn bucket_w(avg_ua: i64, avg_uv: u32) -> f64 {
    avg_ua as f64 * avg_uv as f64 / 1e12
}

/// Time-integral energy of one closed bucket in mWh:
/// `P(W) = ua·µV × 1e-12`, `mWh = P × dur_ms / 3600 × 1000 = P × dur_ms / 3.6`.
fn bucket_mwh(avg_ua: i64, avg_uv: u32, dur_ms: u64) -> f64 {
    avg_ua as f64 * avg_uv as f64 * dur_ms as f64 / 3.6e15
}

/// UTC calendar-day key of an epoch-millisecond timestamp (`YYYY-MM-DD`).
pub fn day_key(t_ms: u64) -> String {
    let (y, m, d) = civil_from_days((t_ms / 86_400_000) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Howard Hinnant's `civil_from_days`: days since 1970-01-01 → (y, m, d).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Builds the digest from the closed buckets, filtered to
/// `[now - window_s, now]`. Day keys use UTC (the display layer may add the
/// device offset).
pub fn build(history: &[super::model::PowerBucket], window_s: u64, now_ms: u64) -> PowerReport {
    let cutoff = now_ms.saturating_sub(window_s.saturating_mul(1000));
    let mut rep = PowerReport {
        window_s,
        on_mwh: 0.0,
        off_mwh: 0.0,
        charge_mwh: 0.0,
        on_min: 0,
        off_min: 0,
        avg_w_on: None,
        avg_w_off: None,
        peak_w: None,
        peak_temp_c: None,
        samples: 0,
        days: Vec::new(),
        by_profile: Vec::new(),
        by_package: Vec::new(),
    };
    let mut days: BTreeMap<String, DayAcc> = BTreeMap::new();
    let mut prof: BTreeMap<String, UseAcc> = BTreeMap::new();
    let mut pkg: BTreeMap<String, UseAcc> = BTreeMap::new();
    let mut on_temp_weight = 0.0f64;
    let mut on_temp_sum = 0.0f64;
    for b in history {
        if b.t_ms < cutoff || b.dur_ms == 0 {
            continue;
        }
        rep.samples += 1;
        let e = bucket_mwh(b.avg_ua, b.avg_uv, b.dur_ms);
        let w = bucket_w(b.avg_ua, b.avg_uv);
        let minutes = b.dur_ms / 60_000;
        let day = days.entry(day_key(b.t_ms)).or_default();
        if e >= 0.0 {
            if b.screen_on {
                rep.on_mwh += e;
                rep.on_min += minutes;
                day.on_mwh += e;
                day.on_min += minutes;
                pkg.entry(b.pkg.clone().unwrap_or_else(|| "unknown".into()))
                    .or_default()
                    .add(e, minutes);
                if let Some(t) = b.avg_temp_c {
                    on_temp_sum += t as f64 * b.dur_ms as f64;
                    on_temp_weight += b.dur_ms as f64;
                }
            } else {
                rep.off_mwh += e;
                rep.off_min += minutes;
                day.off_mwh += e;
                day.off_min += minutes;
            }
            prof.entry(b.profile.clone().unwrap_or_else(|| "unknown".into()))
                .or_default()
                .add(e, minutes);
            if rep.peak_w.is_none_or(|p| w > p) {
                rep.peak_w = Some(w);
            }
        } else {
            rep.charge_mwh += -e;
            day.charge_mwh += -e;
        }
        if let Some(t) = b.max_temp_c {
            rep.peak_temp_c = Some(rep.peak_temp_c.map_or(t, |p| p.max(t)));
            day.max_temp_c = Some(day.max_temp_c.map_or(t, |p| p.max(t)));
        }
    }
    if on_temp_weight > 0.0 {
        let avg = (on_temp_sum / on_temp_weight) as f32;
        for acc in days.values_mut() {
            if acc.on_min > 0 {
                acc.avg_temp_c = Some(avg);
            }
        }
    }
    rep.avg_w_on = avg_w(rep.on_mwh, rep.on_min);
    rep.avg_w_off = avg_w(rep.off_mwh, rep.off_min);
    rep.days = days.into_iter().map(|(day, a)| a.finish(day)).collect();
    rep.by_profile = prof
        .into_iter()
        .map(|(key, a)| a.finish(key))
        .collect::<Vec<_>>();
    rep.by_profile.sort_by(|a, b| b.mwh.total_cmp(&a.mwh));
    rep.by_package = pkg
        .into_iter()
        .map(|(key, a)| a.finish(key))
        .collect::<Vec<_>>();
    rep.by_package.sort_by(|a, b| b.mwh.total_cmp(&a.mwh));
    rep.by_package.truncate(5);
    rep
}

/// Loads the persisted history from `power-history.jsonl` and builds the
/// digest for the default 24 h window (on-demand; no sampler is started).
pub fn build_from_store(state_dir: &Path) -> PowerReport {
    let now = super::model::now_ms();
    let buckets = store::load_history(state_dir);
    build(&buckets, DEFAULT_WINDOW_S, now)
}

fn avg_w(mwh: f64, minutes: u64) -> Option<f64> {
    if minutes == 0 {
        None
    } else {
        Some(mwh / minutes as f64 * 60.0 / 1000.0)
    }
}

#[derive(Default)]
struct DayAcc {
    on_mwh: f64,
    off_mwh: f64,
    charge_mwh: f64,
    on_min: u64,
    off_min: u64,
    avg_temp_c: Option<f32>,
    max_temp_c: Option<f32>,
}

impl DayAcc {
    fn finish(self, day: String) -> DayRow {
        DayRow {
            day,
            on_mwh: self.on_mwh,
            off_mwh: self.off_mwh,
            charge_mwh: self.charge_mwh,
            on_min: self.on_min,
            off_min: self.off_min,
            avg_temp_c: self.avg_temp_c,
            max_temp_c: self.max_temp_c,
        }
    }
}

#[derive(Default)]
struct UseAcc {
    mwh: f64,
    min: u64,
}

impl UseAcc {
    fn add(&mut self, mwh: f64, min: u64) {
        self.mwh += mwh;
        self.min += min;
    }
    fn finish(self, key: String) -> UseRow {
        UseRow {
            key,
            mwh: self.mwh,
            min: self.min,
        }
    }
}
