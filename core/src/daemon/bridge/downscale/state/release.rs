//! Downscale release/restore helpers.

use super::*;

/// Restores every held package; a failed restore keeps the record for retry.
pub(crate) fn release(st: &mut DownscaleState) -> Result<bool, String> {
    if st.apps.is_empty() {
        return Ok(false);
    }
    let host = Host::detect();
    let mut keep = BTreeMap::new();
    let mut first_err = None;
    let mut changed = false;
    for (pkg, rec) in std::mem::take(&mut st.apps) {
        if restore_one(&host, &pkg, Some(rec.clone())) {
            changed = true;
        } else {
            if first_err.is_none() {
                first_err = Some(format!("could not restore {pkg}"));
            }
            keep.insert(pkg, rec);
        }
    }
    st.apps = keep;
    st.last_checked = None;
    match first_err {
        Some(e) => Err(e),
        None => Ok(changed),
    }
}

pub(super) fn restore_one(host: &Host, pkg: &str, rec: Option<AppliedApp>) -> bool {
    let Some(rec) = rec else {
        return true;
    };
    // Do not overwrite a newer user/MIUI choice. Only undo a value we can
    // still prove we applied; an unreadable state keeps the record for retry.
    match host.current(pkg) {
        Some(live) if live == Some(rec.applied.clone()) => {}
        Some(_) => {
            info(format!(
                "{pkg}: downscale changed externally; leaving the newer value"
            ));
            return true;
        }
        None => {
            warn(format!(
                "{pkg}: downscale state unreadable; keeping restore record"
            ));
            return false;
        }
    }
    let result = match rec.prior.as_deref() {
        Some(prior) => host.apply(pkg, prior),
        None => host.disable(pkg),
    };
    match result {
        Ok(()) => {
            info(format!(
                "{pkg}: downscale restored to {}",
                platform_compat::prior_label(&rec.prior)
            ));
            true
        }
        Err(e) => {
            warn(format!("{pkg}: downscale restore failed: {e}"));
            false
        }
    }
}
