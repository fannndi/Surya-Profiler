//! Startup announcement and crash restore scheduling.

use super::*;

pub(super) fn announce(publisher: &Publisher) {
    publisher.emit(&Event::Hello {
        version: VERSION,
        pid: std::process::id(),
    });
}

pub(super) fn schedule_initial_restore(rt: &mut Runtime, needed: bool) {
    if needed {
        rt.log("config disabled with an active profile; scheduling stock restore");
        let _ = rt.work_tx.send(Work::Restore);
    }
}

/// Startup active detection, fail closed (AGENTS rule 9): a corrupt
/// `state.json` must schedule the stock restore instead of reading as "no
/// profile is active" through the lenient reader, which would leave the
/// device tuned until the next enable. The placeholder is cleared when the
/// scheduled restore completes (same contract as `engine_driver::active`).
pub(super) fn startup_active(store: &Store, publisher: &Publisher) -> Option<String> {
    match store.load_state_strict() {
        Ok(state) => state.and_then(|s| s.active),
        Err(e) => {
            publisher.log(&format!(
                "state: state.json is corrupt ({e}); scheduling restore"
            ));
            Some("<corrupt>".into())
        }
    }
}

/// Crash recovery when the service was already disabled: `evaluate` will not
/// run, so a leftover saver/input-suspend/thermal hold would otherwise
/// survive forever. Release it once here; on failure keep the gate closed
/// (safe) and leave the repair to `surya-prof clean`.
pub(super) fn release_stale_holds(bridge: &Bridge, publisher: &Publisher, enabled: bool) {
    if enabled || !bridge.has_holds() {
        return;
    }
    publisher.log("bridge: config disabled; releasing stale holds");
    let rep = bridge.release_all();
    if rep.ok() {
        bridge.resume();
    } else {
        publisher.log(&format!(
            "bridge: stale hold release failed: {:?}",
            rep.failures()
        ));
    }
}
