//! Partial wake-lock fallback parser.

use super::*;

pub(super) fn parse_wake_locks(text: &str) -> Vec<DrainRow> {
    let mut rows: Vec<DrainRow> = Vec::new();
    let mut in_block = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if !in_block {
            if trimmed.starts_with("All partial wake locks:") {
                in_block = true;
            }
            continue;
        }
        if !line.starts_with(' ') || trimmed.is_empty() {
            break;
        }
        let Some(rest) = trimmed.strip_prefix("Wake lock ") else {
            break;
        };
        let Some((uid, tail)) = rest.split_once(':') else {
            continue;
        };
        let uid = uid.trim();
        if uid.is_empty() {
            continue;
        }
        let Some(ms) = duration_ms(tail) else {
            continue;
        };
        if ms == 0 {
            continue;
        }
        let value = ms as f64 / 1000.0;
        if let Some(row) = rows.iter_mut().find(|r| r.uid.as_deref() == Some(uid)) {
            row.value += value;
        } else {
            rows.push(DrainRow {
                value,
                share_pct: 0.0,
                kind: "app".into(),
                label: format!("UID {}", uid_numeric(uid).unwrap_or(0)),
                uid: Some(uid.to_string()),
            });
        }
    }
    rows
}
