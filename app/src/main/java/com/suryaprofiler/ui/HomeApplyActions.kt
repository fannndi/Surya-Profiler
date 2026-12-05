package com.suryaprofiler.ui

import com.suryaprofiler.core.ApplyReport
import com.suryaprofiler.core.Tuner
import com.suryaprofiler.dynamic.DaemonLink
import com.suryaprofiler.dynamic.DynamicProfileState
import com.suryaprofiler.protocol.DaemonCommands
import com.suryaprofiler.protocol.ProfileId
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.withTimeoutOrNull

/**
 * Service on: the daemon is the single writer — write the base, ask it
 * to apply now, wait for the applied event (it carries real counters).
 */
internal suspend fun HomeViewModel.applyViaDaemon(profileId: String) {
    // capture the seq BEFORE writing config: the config_changed hint can
    // make the daemon re-evaluate and emit an applied event that bumps
    // the seq before set_base is sent.
    val seq = DynamicProfileState.currentAppliedSeq()
    config.baseProfile = profileId
    if (config.baseProfile != profileId) {
        _state.update { it.copy(busy = null, error = "Could not persist the base profile") }
        return
    }
    val sent = DaemonLink.send(DaemonCommands.setBase(ProfileId.require(profileId)))
    val ev = if (sent) {
        withTimeoutOrNull(15_000) {
            DynamicProfileState.appliedEvents
                .filterNotNull()
                .first { it.seq > seq && it.profile == profileId && it.reason == "base" }
        }
    } else {
        null
    }
    val status = runCatching { Tuner.status() }.getOrNull()
    val cards = refreshPlans()
    val report = ev?.let {
        ApplyReport(
            mode = "apply",
            profile = it.profile,
            wrote = it.wrote,
            unchanged = 0,
            verified = it.verified,
            failed = it.failed,
            locked = emptyList(),
            results = emptyList(),
            errors = listOfNotNull(it.error),
            ok = it.ok,
            snapshotCreated = false,
            active = if (it.ok) it.profile else null,
        )
    }
    _state.update {
        it.copy(
            busy = null,
            report = report,
            status = status,
            cards = cards,
            error = if (ev == null) "Daemon did not confirm the apply" else null,
        )
    }
}

/** Service off: direct CLI apply (no daemon available). */
internal suspend fun HomeViewModel.applyViaCli(profileId: String) {
    runCatching {
        val report = Tuner.apply(profileId)
        report to Tuner.status()
    }.onSuccess { (report, status) ->
        if (report.ok) config.baseProfile = profileId
        // mirror into the shared dynamic profile state so the Service row
        // shows the manual decision with a fresh reason (the service
        // will overwrite both on its next own decision)
        if (report.ok) {
            DynamicProfileState.appliedProfile.value = profileId
            DynamicProfileState.reason.value = null
        }
        val cards = refreshPlans()
        _state.update {
            it.copy(busy = null, report = report, status = status, cards = cards)
        }
    }.onFailure { e ->
        _state.update {
            it.copy(busy = null, error = "Apply failed: ${e.message ?: e}")
        }
    }
}
