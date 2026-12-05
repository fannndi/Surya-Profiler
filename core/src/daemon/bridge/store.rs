//! Bridge recovery + holds persistence.

use super::*;
use std::io::Write;

impl Bridge {
    /// Loads persisted holds from a previous run (crash recovery).
    pub(crate) fn recover(
        state_dir: &Path,
        publisher: Arc<Publisher>,
        flags: Option<Arc<LiveFlags>>,
    ) -> Arc<Bridge> {
        let holds_path = state_dir.join("holds.json");
        let affinity_path = state_dir.join("affinity.json");
        let animation_path = state_dir.join("animation.json");
        let downscale_path = state_dir.join("downscale.json");
        let display_path = state_dir.join("display.json");
        let holds_missing = !holds_path.exists();
        let loaded_holds = read_holds_file(&holds_path);
        let holds_load_error = loaded_holds.as_ref().err().cloned();
        let holds = loaded_holds.unwrap_or_default();
        let affinity: affinity::AffinityState = load_side(&affinity_path, "affinity", &publisher);
        let animation: animation::AnimationState =
            load_side(&animation_path, "animation", &publisher);
        let downscale: downscale::DownscaleState =
            load_side(&downscale_path, "downscale", &publisher);
        let display: display::DisplayState = load_side(&display_path, "display", &publisher);
        let live_thermal_takeover = thermal::marker_exists()
            || thermal::map_contains_owned()
            || thermal::read_i32(&thermal::sconfig_path()).is_some_and(thermal::is_custom_index);
        let holds_recovery_blocked = holds_recovery_blocked(
            holds_missing,
            holds_load_error.as_deref(),
            live_thermal_takeover,
        );
        if let Some(err) = &holds_load_error {
            if !holds_missing {
                publisher.log(&format!("bridge: could not recover holds: {err}"));
            }
        }
        if holds_recovery_blocked {
            publisher.log(
                "bridge: holds state is missing/corrupt while a thermal takeover is live; refusing new thermal writes until release",
            );
        }
        if holds.saver_held
            || holds.input_suspend_held
            || holds.thermal_held
            || holds.dev_options_held
        {
            publisher.log("bridge: recovered holds from previous run");
        }
        if affinity.active() {
            publisher.log(&format!(
                "bridge: recovered {} affinity thread(s) for {}",
                affinity.threads.len(),
                affinity.target.as_deref().unwrap_or("?")
            ));
        }
        if downscale.active() {
            publisher.log(&format!(
                "bridge: recovered {} downscale app(s)",
                downscale.apps.len()
            ));
        }
        if animation.active() {
            publisher.log(&format!(
                "bridge: recovered animation preset {:?}",
                animation.applied.as_deref().unwrap_or("?")
            ));
        }
        if display.active() {
            publisher.log(&format!(
                "bridge: recovered display preset {:?}",
                display.applied.as_deref().unwrap_or("?")
            ));
        }
        let bridge = Arc::new(Bridge {
            holds_path,
            affinity_path,
            animation_path,
            downscale_path,
            display_path,
            publisher,
            holds_cache: Mutex::new(HoldsInfo::default()),
            state: Mutex::new(State {
                thermal_refresh_pending: holds.thermal_held,
                thermal_retry: Default::default(),
                affinity,
                animation,
                wifi: Default::default(),
                downscale,
                display,
                holds,
                holds_recovery_blocked,
            }),
            saver_override: AtomicI8::new(-1),
            flags,
            blocked: AtomicBool::new(false),
        });
        bridge.refresh_attribution();
        bridge
    }

    /// Atomic, durable write (tmp + fsync + rename + directory fsync). A crash
    /// mid-write must never corrupt the restore points. Callers performing a
    /// write-ahead hold must check the returned error before touching the device.
    pub(crate) fn persist(&self, st: &State) -> Result<(), String> {
        let file = HoldsFile {
            saver_held: st.holds.saver_held,
            saver_saved: st.holds.saver_saved,
            input_suspend_held: st.holds.input_suspend_held,
            input_suspend_saved: st.holds.input_suspend_saved.clone(),
            dev_options_held: st.holds.dev_options_held,
            dev_options_saved: st.holds.dev_options_saved.clone(),
            thermal_held: st.holds.thermal_held,
            thermal_saved_sconfig: st.holds.thermal_saved_sconfig,
            thermal_profile: st.holds.thermal_profile.clone(),
            thermal_yield: st.holds.thermal_yield,
        };
        let result = write_json_atomic(&self.holds_path, &file);
        if let Err(e) = &result {
            self.log_event(format!("holds persistence failed: {e}"));
        }
        result
    }

    /// Persists the thread-placement state (`affinity.json`), separately from
    /// `holds.json` because a game can own a dozen per-tid restore points.
    pub(crate) fn persist_affinity(&self, st: &State) -> Result<(), String> {
        self.persist_affinity_state(&st.affinity)
    }

    /// Write-ahead variant used by the sync modules: persist the capture
    /// before any device write.
    pub(crate) fn persist_affinity_state(
        &self,
        state: &affinity::AffinityState,
    ) -> Result<(), String> {
        let result = self.persist_json(&self.affinity_path, state);
        if let Err(e) = &result {
            self.log_event(format!("affinity state persistence failed: {e}"));
        }
        result
    }

    /// Persists per-app render-scale holds (`downscale.json`).
    pub(crate) fn persist_downscale(&self, st: &State) -> Result<(), String> {
        self.persist_downscale_state(&st.downscale)
    }

    pub(crate) fn persist_downscale_state(
        &self,
        state: &downscale::DownscaleState,
    ) -> Result<(), String> {
        let result = self.persist_json(&self.downscale_path, state);
        if let Err(e) = &result {
            self.log_event(format!("render-scale state persistence failed: {e}"));
        }
        result
    }

    /// Persists the animation-scale original/preset (`animation.json`).
    pub(crate) fn persist_animation(&self, st: &State) -> Result<(), String> {
        self.persist_animation_state(&st.animation)
    }

    pub(crate) fn persist_animation_state(
        &self,
        state: &animation::AnimationState,
    ) -> Result<(), String> {
        let result = self.persist_json(&self.animation_path, state);
        if let Err(e) = &result {
            self.log_event(format!("animation state persistence failed: {e}"));
        }
        result
    }

    /// Persists the global display original/preset (`display.json`).
    pub(crate) fn persist_display(&self, st: &State) -> Result<(), String> {
        self.persist_display_state(&st.display)
    }

    pub(crate) fn persist_display_state(
        &self,
        state: &display::DisplayState,
    ) -> Result<(), String> {
        let result = self.persist_json(&self.display_path, state);
        if let Err(e) = &result {
            self.log_event(format!("display state persistence failed: {e}"));
        }
        result
    }

    fn persist_json<T: serde::Serialize>(&self, path: &Path, value: &T) -> Result<(), String> {
        write_json_atomic(path, value)
    }
}

/// Side-hold state with visible recovery. A corrupt/missing ledger cannot
/// reconstruct the user's original; log it instead of silently pretending
/// the surface was never active (which would let the next sync recapture
/// our own value as the "original").
fn load_side<T>(path: &Path, label: &str, publisher: &Publisher) -> T
where
    T: serde::de::DeserializeOwned + Default,
{
    match fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<T>(&text) {
            Ok(value) => value,
            Err(e) => {
                publisher.log(&format!(
                    "bridge: {label} state is corrupt ({e}); starting empty"
                ));
                T::default()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => T::default(),
        Err(e) => {
            publisher.log(&format!(
                "bridge: {label} state read failed ({e}); starting empty"
            ));
            T::default()
        }
    }
}

fn read_holds_file(path: &Path) -> Result<Holds, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file: HoldsFile =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Holds {
        saver_held: file.saver_held,
        saver_saved: file.saver_saved,
        input_suspend_held: file.input_suspend_held,
        input_suspend_saved: file.input_suspend_saved,
        dev_options_held: file.dev_options_held,
        dev_options_saved: file.dev_options_saved,
        thermal_held: file.thermal_held,
        thermal_saved_sconfig: file.thermal_saved_sconfig,
        thermal_profile: file.thermal_profile,
        thermal_yield: file.thermal_yield,
    })
}

fn holds_recovery_blocked(missing: bool, load_error: Option<&str>, live_thermal: bool) -> bool {
    live_thermal && (missing || load_error.is_some())
}

fn write_json_atomic<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| format!("{}: serialize: {e}", path.display()))?;
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
    if let Some(parent) = parent {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    let result = (|| {
        let mut file = fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        file.write_all(text.as_bytes())
            .map_err(|e| format!("{}: {e}", tmp.display()))?;
        file.sync_all()
            .map_err(|e| format!("{}: fsync: {e}", tmp.display()))?;
        fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))?;
        sync_parent(path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(unix)]
fn sync_parent(path: &Path) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::File::open(parent)
        .and_then(|dir| dir.sync_all())
        .map_err(|e| format!("{}: fsync: {e}", parent.display()))
}

#[cfg(not(unix))]
fn sync_parent(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests;
