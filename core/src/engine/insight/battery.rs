//! `dumpsys battery` health parser (read-only).
//!
//! The daemon already reads the sysfs fuel gauge for live values; this adds
//! the framework's health word and the values that only BatteryService
//! reports, without writing anything.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct BatteryHealthSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health_code: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub health: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temp_c: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voltage_v: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charge_counter_uah: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cycle_count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub technology: Option<String>,
}

/// Parses the text from `dumpsys battery`.
pub fn parse(text: &str) -> BatteryHealthSnapshot {
    let mut out = BatteryHealthSnapshot::default();
    for line in text.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        match key {
            "health" => {
                out.health_code = value.parse().ok();
                out.health = out.health_code.map(health_label).map(str::to_string);
            }
            "level" => out.level = value.parse().ok(),
            "status" => out.status = value.parse().ok(),
            "temperature" => {
                out.temp_c = value.parse::<f32>().ok().map(|t| t / 10.0);
            }
            "voltage" => {
                out.voltage_v = value.parse::<f32>().ok().map(|v| v / 1000.0);
            }
            "Charge counter" | "charge counter" => {
                out.charge_counter_uah = value.parse().ok();
            }
            "cycle count" | "cycle_count" | "Cycle count" => {
                out.cycle_count = value.parse().ok();
            }
            "technology" if !value.is_empty() => {
                out.technology = Some(value.to_string());
            }
            _ => {}
        }
    }
    out
}

/// BatteryService health constants -> the words `dumpsys battery` uses.
pub fn health_label(code: u32) -> &'static str {
    match code {
        1 => "Unknown",
        2 => "Good",
        3 => "Overheat",
        4 => "Dead",
        5 => "Over voltage",
        6 => "Unspecified failure",
        7 => "Cold",
        _ => "Unknown",
    }
}
