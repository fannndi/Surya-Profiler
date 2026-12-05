//! `dumpsys batterystats` parser (read-only).
//!
//! Two shapes are accepted:
//! - Android 12/13 `Estimated power use (mAh):` with `UID u0a123: 5.67`
//!   rows and device rows such as `Screen: 12.3`.
//! - The fallback `All partial wake locks:` list, used when the ROM prints
//!   no power estimate. Values are seconds instead of mAh (the `unit` field
//!   makes that explicit).
//!
//! The parser never invents a row: a missing section yields `source=none`.
use serde::{Deserialize, Serialize};

mod wake;
/// Most rows carried to the app (the UI shows fewer).
pub const MAX_ROWS: usize = 40;
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct DrainRow {
    pub value: f64,
    pub share_pct: f64,
    /// `app` | `system` | `hw`
    pub kind: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct TopDrainSnapshot {
    /// `power` | `wake` | `none`
    pub source: String,
    /// `mAh` | `s`
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    pub total: f64,
    pub rows: Vec<DrainRow>,
}
/// Parses one `dumpsys batterystats` text.
pub fn parse(text: &str) -> TopDrainSnapshot {
    let since = find_since(text);
    let power = parse_power(text);
    if !power.rows.is_empty() {
        let total = power.total.max(0.0);
        let mut rows = power.rows;
        for row in &mut rows {
            row.share_pct = if total > 0.0 {
                (row.value * 100.0 / total * 10.0).round() / 10.0
            } else {
                0.0
            };
        }
        rows.sort_by(|a, b| b.value.total_cmp(&a.value));
        rows.truncate(MAX_ROWS);
        return TopDrainSnapshot {
            source: "power".into(),
            unit: "mAh".into(),
            since,
            total,
            rows,
        };
    }
    let mut rows = wake::parse_wake_locks(text);
    if !rows.is_empty() {
        let total: f64 = rows.iter().map(|r| r.value).sum();
        for row in &mut rows {
            row.share_pct = if total > 0.0 {
                (row.value * 100.0 / total * 10.0).round() / 10.0
            } else {
                0.0
            };
        }
        rows.sort_by(|a, b| b.value.total_cmp(&a.value));
        rows.truncate(MAX_ROWS);
        return TopDrainSnapshot {
            source: "wake".into(),
            unit: "s".into(),
            since,
            total,
            rows,
        };
    }
    TopDrainSnapshot {
        source: "none".into(),
        unit: "mAh".into(),
        since,
        total: 0.0,
        rows: Vec::new(),
    }
}
#[derive(Default)]
struct PowerRows {
    rows: Vec<DrainRow>,
    total: f64,
}
fn parse_power(text: &str) -> PowerRows {
    let mut out = PowerRows::default();
    let mut lines = text.lines();
    let mut in_block = false;
    let mut block_indent = 0usize;
    for line in lines.by_ref() {
        let trimmed = line.trim_start();
        if !in_block {
            if trimmed.starts_with("Estimated power use") {
                in_block = true;
                block_indent = line.len() - trimmed.len();
            }
            continue;
        }
        if trimmed.starts_with("All partial wake locks:")
            || trimmed.starts_with("Battery History:")
            || trimmed.starts_with("Per-UID")
        {
            break;
        }
        let indent = line.len() - line.trim_start().len();
        if !trimmed.is_empty() && indent <= block_indent && !trimmed.starts_with("UID ") {
            // The block ended. Device rows can sit at the same indent as
            // the header on some dumpsys versions; accept a known row.
            if parse_hw(trimmed).is_none() {
                break;
            }
        }
        if let Some(idx) = trimmed.find("Computed drain:") {
            out.total =
                first_number(&trimmed[idx + "Computed drain:".len()..]).unwrap_or(out.total);
        }
        if let Some((uid, value)) = parse_uid(trimmed) {
            out.rows.push(DrainRow {
                value,
                share_pct: 0.0,
                kind: "app".into(),
                label: format!("UID {}", uid_numeric(&uid).unwrap_or(0)),
                uid: Some(uid),
            });
            continue;
        }
        if let Some((label, value)) = parse_hw(trimmed) {
            out.rows.push(DrainRow {
                value,
                share_pct: 0.0,
                kind: "hw".into(),
                label,
                uid: None,
            });
        }
    }
    if out.total <= 0.0 {
        // Android's computed drain is missing: use the device rows, then the
        // largest row, then the sum (same documented fallback as the app).
        let hw: f64 = out
            .rows
            .iter()
            .filter(|r| r.kind == "hw")
            .map(|r| r.value)
            .sum();
        let max = out.rows.iter().map(|r| r.value).fold(0.0, f64::max);
        let sum: f64 = out.rows.iter().map(|r| r.value).sum();
        out.total = if hw > 0.0 {
            hw
        } else if max > 0.0 {
            max
        } else {
            sum
        };
    }
    out
}
fn find_since(text: &str) -> Option<String> {
    text.lines()
        .find_map(|line| line.trim().strip_prefix("Time on battery:"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
fn parse_uid(line: &str) -> Option<(String, f64)> {
    let body = line
        .strip_prefix("UID ")
        .or_else(|| line.strip_prefix("Uid "))?;
    let (uid, rest) = body.split_once(':')?;
    let uid = uid.trim();
    if uid.is_empty() {
        return None;
    }
    Some((uid.to_string(), first_number(rest)?))
}
fn parse_hw(line: &str) -> Option<(String, f64)> {
    let (label, rest) = line.split_once(':')?;
    let label = label.trim();
    if label.is_empty()
        || label.len() > 40
        || label.starts_with("Wake lock ")
        || label.starts_with("All ")
        || label.contains("UID ")
        || label.contains("Uid ")
        || matches!(
            label,
            "Capacity" | "Computed drain" | "Over-counted" | "Unaccounted" | "User"
        )
        || label.starts_with("Global")
    {
        return None;
    }
    let value = first_number(rest)?;
    Some((label.to_string(), value))
}
fn first_number(s: &str) -> Option<f64> {
    let mut start = None;
    for (i, c) in s.char_indices() {
        if c.is_ascii_digit() || (c == '-' && start.is_none()) {
            if start.is_none() {
                start = Some(i);
            }
        } else if start.is_some() && c != '.' {
            break;
        }
    }
    let start = start?;
    let tail = &s[start..];
    let end = tail
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(tail.len());
    tail[..end].parse().ok()
}
/// `u0a123` -> 10123; a plain numeric UID stays numeric.
pub fn uid_numeric(uid: &str) -> Option<u32> {
    if let Ok(v) = uid.parse::<u32>() {
        return Some(v);
    }
    let rest = uid.strip_prefix('u')?;
    let (user, tail) = rest.split_once('a')?;
    let user: u32 = user.parse().ok()?;
    let app: u32 = tail.parse().ok()?;
    Some(user * 100_000 + 10_000 + app)
}
fn duration_ms(s: &str) -> Option<u64> {
    let mut total = 0u64;
    let mut seen = false;
    for token in s.split_whitespace() {
        let split = token
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(token.len());
        let (digits, rest) = token.split_at(split);
        if digits.is_empty() {
            continue;
        }
        let unit = if rest.is_empty() { "ms" } else { rest };
        if !matches!(unit, "d" | "h" | "m" | "s" | "ms") {
            continue;
        }
        total = total.saturating_add(unit_ms(digits, unit)?);
        seen = true;
    }
    seen.then_some(total)
}
fn unit_ms(num: &str, unit: &str) -> Option<u64> {
    let n: u64 = num.parse().ok()?;
    Some(match unit {
        "d" => n * 86_400_000,
        "h" => n * 3_600_000,
        "m" => n * 60_000,
        "s" => n * 1_000,
        _ => n,
    })
}
