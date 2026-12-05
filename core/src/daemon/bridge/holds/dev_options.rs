//! Developer-options spoof state (re-exported by `holds.rs`).

use super::Holds;
use serde::{Deserialize, Serialize};

/// Captured Developer options / adb values for one hold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct DevOptionsSaved {
    #[serde(default)]
    pub development_settings: Option<String>,
    #[serde(default)]
    pub adb: Option<String>,
    #[serde(default)]
    pub adb_wifi: Option<String>,
}

/// Developer-options spoof state machine action.
#[derive(Debug)]
pub enum DevOptionsAction {
    None,
    Engage,
    Keep,
    Restore(DevOptionsSaved),
}

impl Holds {
    /// `live` = current global values; `want` = a selected app is in front.
    /// The first engage captures the restore point; while held, a value that
    /// something else turned back on is re-asserted (the capture stays).
    pub fn request_dev_options(
        &self,
        live: DevOptionsSaved,
        want: bool,
    ) -> (Holds, DevOptionsAction) {
        let all_off = |s: &DevOptionsSaved| {
            s.development_settings.as_deref().is_none_or(|v| v == "0")
                && s.adb.as_deref().is_none_or(|v| v == "0")
                && s.adb_wifi.as_deref().is_none_or(|v| v == "0")
        };
        match (want, self.dev_options_held) {
            (true, false) => {
                let action = if all_off(&live) {
                    DevOptionsAction::Keep
                } else {
                    DevOptionsAction::Engage
                };
                (
                    Holds {
                        dev_options_held: true,
                        dev_options_saved: live,
                        ..self.clone()
                    },
                    action,
                )
            }
            (true, true) => {
                if all_off(&live) {
                    (self.clone(), DevOptionsAction::Keep)
                } else {
                    (self.clone(), DevOptionsAction::Engage)
                }
            }
            (false, true) => (
                Holds {
                    dev_options_held: false,
                    dev_options_saved: DevOptionsSaved::default(),
                    ..self.clone()
                },
                DevOptionsAction::Restore(self.dev_options_saved.clone()),
            ),
            (false, false) => (self.clone(), DevOptionsAction::None),
        }
    }
}
