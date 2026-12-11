package com.suryaprofiler.ui

import androidx.lifecycle.viewModelScope
import com.suryaprofiler.core.ApplyReport
import com.suryaprofiler.core.Profile
import com.suryaprofiler.core.Tuner
import com.suryaprofiler.core.runCatchingSuspend
import com.suryaprofiler.dynamic.DaemonLink
import com.suryaprofiler.dynamic.DynamicProfileService
import com.suryaprofiler.dynamic.ServiceOffCoordinator
import com.suryaprofiler.dynamic.StockRestore
import com.suryaprofiler.dynamic.DynamicProfileState
import com.suryaprofiler.dynamic.qosRelease
import com.suryaprofiler.dynamic.qosReleaseAdaptive
import com.suryaprofiler.dynamic.stuneBoost
import com.suryaprofiler.dynamic.thermalAnticipation
import com.suryaprofiler.protocol.DaemonCommands
import com.suryaprofiler.protocol.ProfileId
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull

/** Manual tap: apply now and remember it as the universal base. */
internal fun HomeViewModel.apply(profileId: String) {
    if (_state.value.busy != null) return
    _state.update { it.copy(busy = profileId, error = null) }
    viewModelScope.launch(Dispatchers.IO) {
        if (DaemonLink.connected()) applyViaDaemon(profileId) else applyViaCli(profileId)
    }
}

/** Switch toggle: ON starts the service; OFF restores stock + stops. */
internal fun HomeViewModel.onServiceToggle(v: Boolean) {
    if (v) {
        setServiceEnabled(true)
    } else if (_state.value.status?.snapshot != null) {
        _state.update { it.copy(confirmServiceOff = true) }
    } else {
        setServiceEnabled(false)
    }
}

/**
 * Dynamic Profile toggle: pure config write. The running service
 * observes the flow and re-evaluates instantly; while the service is
 * off nothing happens (the value is picked up at next start).
 */
internal fun HomeViewModel.onDynamicToggle(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) { config.dynamicEnabled = v }
}

/** Thermal takeover is a pure config write; the daemon applies it. */
internal fun HomeViewModel.onCustomThermal(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) { config.customThermal = v }
}

/** Freq floor audit sentinel: pure config write, daemon picks it up. */
internal fun HomeViewModel.onFreqFloorAudit(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) { config.freqFloorAudit = v }
}

/** Experimental stale QoS release: pure config write, daemon owns the write. */
internal fun HomeViewModel.onQosRelease(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) { config.qosRelease = v }
}
/** Adaptive stale QoS release: touch/PSI-gated, pure config write. */
internal fun HomeViewModel.onQosReleaseAdaptive(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) { config.qosReleaseAdaptive = v }
}

/** Experimental schedtune touch boost: pure config write, daemon owns it. */
internal fun HomeViewModel.onStuneBoost(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) { config.stuneBoost = v }
}

/** Thermal anticipation toggle: pure config write, daemon owns the caps. */
internal fun HomeViewModel.onThermalAnticipation(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) { config.thermalAnticipation = v }
}

/** Opt-in thread placement: pure config write, daemon picks it up. */
internal fun HomeViewModel.onThreadAffinity(v: Boolean) {
    viewModelScope.launch(Dispatchers.IO) { config.threadAffinity = v }
}

/** Global display preset: system-wide wm size/density, restored on Service OFF. */
internal fun HomeViewModel.onDisplayScale(v: String) {
    viewModelScope.launch(Dispatchers.IO) { config.displayScale = v }
}

/** R&D switch: daemon-owned, auto-released on Service OFF. */
internal fun HomeViewModel.onRndInputSuspend(v: Boolean) {
    if (!_state.value.serviceRunning) return
    viewModelScope.launch(Dispatchers.IO) { config.rndInputSuspend = v }
}

internal fun HomeViewModel.confirmServiceOff() {
    _state.update { it.copy(confirmServiceOff = false) }
    setServiceEnabled(false)
}

internal fun HomeViewModel.cancelServiceOff() {
    _state.update { it.copy(confirmServiceOff = false) }
}

private fun HomeViewModel.startServiceEnabledNow() {
    // ON during an in-flight OFF cancels it via the generation check.
    serviceGeneration++
    config.enabled = true
    if (!config.enabled) {
        _state.update { it.copy(busy = null, error = "Could not persist enabled=true; retry") }
        return
    }
    if (!DynamicProfileService.start(getApplication())) {
        config.enabled = false
        _state.update { it.copy(busy = null, error = "Failed to start service: start rejected") }
    } else {
        _state.update { it.copy(busy = null, error = null) }
    }
}

internal fun HomeViewModel.setServiceEnabled(v: Boolean) {
    if (v) {
        // A crash mid-OFF leaves enabled=false + restore_pending=true. Do
        // not start a new tuning session on a possibly half-restored device:
        // finish the pending restore first, then enable.
        if (config.restorePending) {
            if (_state.value.busy != null) return
            _state.update { it.copy(busy = "restore-pending", error = null) }
            viewModelScope.launch(Dispatchers.IO) {
                val report = runCatchingSuspend { StockRestore.restore() }.getOrNull()
                if (report?.ok == true && config.confirmServiceOff()) {
                    startServiceEnabledNow()
                } else {
                    // Keep the crash-recovery marker and stay OFF; do not
                    // silently turn the service back ON on a half-restored
                    // device.
                    config.beginServiceOff()
                    _state.update {
                        it.copy(
                            busy = null,
                            error = "Pending restore was not confirmed; the service stays off. " +
                                "Retry when root is available.",
                        )
                    }
                }
            }
            return
        }
        startServiceEnabledNow()
        return
    }
    if (_state.value.busy != null) return
    // A never-tuned install (no snapshot, no active profile) with no daemon
    // cannot restore — but there is nothing to restore. Let the user disable
    // it even when root was revoked or the binary is missing. A failed
    // restore must still keep the service ON when a tuning exists.
    val st = _state.value.status
    if (!DaemonLink.connected() && st != null && st.snapshot == null && st.active == null) {
        viewModelScope.launch(Dispatchers.IO) {
            if (config.disableWithoutRestore()) {
                runCatching { DynamicProfileService.stop(getApplication()) }
                _state.update {
                    it.copy(
                        busy = null,
                        report = null,
                        serviceReason = null,
                        status = it.status?.copy(active = null),
                        error = null,
                    )
                }
            } else {
                _state.update {
                    it.copy(busy = null, error = "Could not persist the service OFF state")
                }
            }
        }
        return
    }
    // OFF = true stock restore: release holds + write stock.json back,
    // verify, then stop. `restore_pending` is persisted first so a process
    // death mid-restore is retried on the next launch. A failed restore
    // keeps the service ON.
    viewModelScope.launch(Dispatchers.IO) {
        val generation = ++serviceGeneration
        _state.update { it.copy(busy = "service-off", error = null) }
        val coordinator = ServiceOffCoordinator(
            begin = { config.beginServiceOff() },
            abort = { config.abortServiceOff() },
            confirm = { config.confirmServiceOff() },
            clearSessionFlag = { if (config.rndInputSuspend) config.rndInputSuspend = false },
            restore = { StockRestore.restore() },
        )
        when (val outcome = coordinator.run { generation == serviceGeneration }) {
            is ServiceOffCoordinator.Outcome.Success -> {
                runCatching { DynamicProfileService.stop(getApplication()) }
                val status = runCatching { Tuner.status() }.getOrNull()
                val cards = refreshPlans()
                _state.update {
                    it.copy(
                        busy = null,
                        report = outcome.report,
                        status = status,
                        cards = cards,
                        serviceReason = null,
                        error = null,
                    )
                }
            }
            ServiceOffCoordinator.Outcome.Cancelled -> {
                runCatching { DynamicProfileService.start(getApplication()) }
                _state.update { it.copy(busy = null, error = null) }
            }
            ServiceOffCoordinator.Outcome.Refused -> {
                _state.update {
                    it.copy(
                        busy = null,
                        error = "Service OFF refused: could not persist restore_pending",
                    )
                }
            }
            is ServiceOffCoordinator.Outcome.RestoreFailed -> {
                runCatching { DynamicProfileService.start(getApplication()) }
                _state.update {
                    it.copy(
                        busy = null,
                        error = "Service off failed: stock restore was not confirmed. " +
                            "The service is still on; retry or run `surya-prof restore`.",
                    )
                }
            }
            is ServiceOffCoordinator.Outcome.ConfirmFailed -> {
                config.abortServiceOff()
                _state.update {
                    it.copy(
                        busy = null,
                        error = "Stock was restored, but the OFF marker could not be " +
                            "cleared; retry before closing the app.",
                    )
                }
            }
        }
    }
}

/** Bring the service back if it is enabled but gone (update, MIUI kill). */
internal fun HomeViewModel.maybeStartService() {
    if (config.enabled && !DynamicProfileState.running.value) {
        if (!DynamicProfileService.start(getApplication())) {
            android.util.Log.w("SuryaProfiler", "service start rejected")
        }
    }
}
