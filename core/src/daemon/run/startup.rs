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
