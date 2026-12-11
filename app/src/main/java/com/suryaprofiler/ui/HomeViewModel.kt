package com.suryaprofiler.ui

import android.app.Application
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import com.suryaprofiler.core.Profile
import com.suryaprofiler.core.RootBridge
import com.suryaprofiler.core.Tuner
import com.suryaprofiler.core.parseProfiles
import com.suryaprofiler.core.runCatchingSuspend
import com.suryaprofiler.dynamic.DaemonLink
import com.suryaprofiler.dynamic.DynamicProfileConfig
import com.suryaprofiler.dynamic.DynamicProfileState
import com.suryaprofiler.dynamic.animationScaleFlow
import com.suryaprofiler.dynamic.drainAlertFlow
import com.suryaprofiler.dynamic.drainAlertRateFlow
import com.suryaprofiler.dynamic.qosReleaseFlow
import com.suryaprofiler.dynamic.qosReleaseAdaptiveFlow
import com.suryaprofiler.dynamic.stuneBoostFlow
import com.suryaprofiler.dynamic.thermalAnticipationFlow
import com.suryaprofiler.dynamic.hibernateAppsFlow
import com.suryaprofiler.dynamic.hibernateMinFlow
import com.suryaprofiler.dynamic.hibernateModeFlow
import com.suryaprofiler.dynamic.hibernatePkgsFlow
import com.suryaprofiler.dynamic.protectedAppsFlow
import com.suryaprofiler.dynamic.tempWarnCFlow
import com.suryaprofiler.dynamic.tempWarnFlow
import com.suryaprofiler.dynamic.wifiKeepFlow
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

/**
 * UI state machine: boot-time deploy + probe, profile rows with live plans,
 * apply/service-off with report dialogs, service status mirror.
 *
 * Responsibility: orchestrating [Tuner] calls and exposing [HomeUiState].
 * Non-goals: tuning logic (Rust core), service decisions (Rust daemon).
 */
class HomeViewModel(app: Application) : AndroidViewModel(app) {

    internal val config = DynamicProfileConfig.get(app)
    private var serviceOffCleaned = false
    /** Cancels an in-flight Service OFF when the user turns it back on. */
    internal var serviceGeneration = 0

    internal val _state = MutableStateFlow(HomeUiState())
    val state: StateFlow<HomeUiState> = _state.asStateFlow()

    init {
        observeService()
        refresh()
    }

    private fun observeService() {
        viewModelScope.launch {
            kotlinx.coroutines.flow.combine(
                config.enabledFlow,
                config.dynamicEnabledFlow,
                config.customThermalFlow,
                config.rndInputSuspendFlow,
                config.appMapFlow,
            ) { enabled, dynamic, thermal, rnd, map ->
                HomeUiState(
                    serviceEnabled = enabled,
                    dynamicEnabled = dynamic,
                    customThermal = thermal,
                    rndInputSuspend = rnd,
                    mappedCount = map.size,
                )
            }.collect { patch ->
                _state.update { current ->
                    current.copy(
                        serviceEnabled = patch.serviceEnabled,
                        dynamicEnabled = patch.dynamicEnabled,
                        customThermal = patch.customThermal,
                        rndInputSuspend = patch.rndInputSuspend,
                        mappedCount = patch.mappedCount,
                    )
                }
            }
        }
        // combine() caps at 5 flows: these toggles get their own collectors.
        for ((flow, set) in listOf(
            config.freqFloorAuditFlow to { s: HomeUiState, v: Boolean ->
                s.copy(freqFloorAudit = v)
            },
            config.qosReleaseFlow to { s: HomeUiState, v: Boolean -> s.copy(qosRelease = v) },
            config.qosReleaseAdaptiveFlow to { s: HomeUiState, v: Boolean ->
                s.copy(qosReleaseAdaptive = v)
            },
            config.stuneBoostFlow to { s: HomeUiState, v: Boolean -> s.copy(stuneBoost = v) },
            config.thermalAnticipationFlow to { s: HomeUiState, v: Boolean ->
                s.copy(thermalAnticipation = v)
            },
            config.threadAffinityFlow to { s: HomeUiState, v: Boolean ->
                s.copy(threadAffinity = v)
            },
        )) {
            viewModelScope.launch {
                flow.collect { v -> _state.update { set(it, v) } }
            }
        }
        viewModelScope.launch {
            config.displayScaleFlow.collect { v ->
                _state.update { it.copy(displayScale = v) }
            }
        }
        viewModelScope.launch {
            config.hideDevOptionsFlow.collect { v ->
                _state.update { it.copy(hideDevOptions = v) }
            }
        }
        viewModelScope.launch {
            config.devHideAppsFlow.collect { v ->
                _state.update { it.copy(devHideApps = v) }
            }
        }
        viewModelScope.launch {
            config.tempWarnFlow.collect { v -> _state.update { it.copy(tempWarn = v) } }
        }
        viewModelScope.launch {
            config.tempWarnCFlow.collect { v -> _state.update { it.copy(tempWarnC = v) } }
        }
        viewModelScope.launch {
            config.drainAlertFlow.collect { v -> _state.update { it.copy(drainAlert = v) } }
        }
        viewModelScope.launch {
            config.drainAlertRateFlow.collect { v ->
                _state.update { it.copy(drainAlertRate = v) }
            }
        }
        viewModelScope.launch {
            config.animationScaleFlow.collect { v -> _state.update { it.copy(animationScale = v) } }
        }
        viewModelScope.launch {
            config.hibernateAppsFlow.collect { v -> _state.update { it.copy(hibernateApps = v) } }
        }
        viewModelScope.launch {
            config.hibernateMinFlow.collect { v -> _state.update { it.copy(hibernateMin = v) } }
        }
        viewModelScope.launch {
            config.hibernateModeFlow.collect { v -> _state.update { it.copy(hibernateMode = v) } }
        }
        viewModelScope.launch {
            config.hibernatePkgsFlow.collect { v -> _state.update { it.copy(hibernatePkgs = v) } }
        }
        viewModelScope.launch {
            config.protectedAppsFlow.collect { v -> _state.update { it.copy(protectedApps = v) } }
        }
        viewModelScope.launch {
            config.wifiKeepFlow.collect { v -> _state.update { it.copy(wifiKeep = v) } }
        }
        viewModelScope.launch {
            DynamicProfileState.running.collect { v -> _state.update { it.copy(serviceRunning = v) } }
        }
        viewModelScope.launch {
            DynamicProfileState.reason.collect { v -> _state.update { it.copy(serviceReason = v) } }
        }
        viewModelScope.launch {
            DynamicProfileState.appliedProfile.collect { id ->
                // the service switched profile in the background while this
                // screen is open -> keep status + plans fresh
                val cur = _state.value.status?.active
                if (id != cur) {
                    // Mirror the fresh daemon event instead of probing the
                    // device with a root CLI call on every app switch (the
                    // VM can be alive while the Activity is stopped).
                    _state.update {
                        it.copy(status = it.status?.copy(active = id))
                    }
                }
            }
        }
    }

    /** Quiet status refresh (on resume) — no deploy, no plans, no spinner. */
    fun refreshLight() {
        if (_state.value.busy != null) return
        // First launch before the APatch grant: deploy failed, the snackbar
        // was dismissed, and the cards are empty. ON_RESUME must retry the
        // deploy, not only probe a binary that is still missing.
        if (_state.value.loading ||
            _state.value.cards.isEmpty() ||
            _state.value.error != null
        ) {
            if (!_state.value.loading) refresh()
            return
        }
        maybeStartService()
        viewModelScope.launch(Dispatchers.IO) {
            runCatching { Tuner.status() }
                .onSuccess { st -> _state.update { it.copy(status = st) } }
        }
    }

    fun refresh() {
        viewModelScope.launch {
            _state.update { it.copy(loading = true, error = null) }
            val deployError = Tuner.deploy(getApplication())
            if (deployError != null) {
                _state.update { it.copy(loading = false, error = deployError) }
                android.util.Log.w("SuryaProfiler", "refresh: abort on deploy error")
                return@launch
            }
            // A crashed Service OFF must be finished before anything else:
            // `restore_pending` is written before `enabled=false`, so a
            // process death mid-restore is retried here.
            if (!config.enabled && !DynamicProfileState.running.value) {
                if (config.restorePending) {
                    val report = runCatchingSuspend { Tuner.restore() }.getOrNull()
                    if (report?.ok == true && config.confirmServiceOff()) {
                        // OFF confirmed; maybeStartService() will stay off.
                    } else {
                        config.abortServiceOff()
                        _state.update {
                            it.copy(
                                error = "Service off was interrupted. Restore was not " +
                                    "confirmed; the service is ON again — retry when ready.",
                            )
                        }
                    }
                } else if (!serviceOffCleaned) {
                    serviceOffCleaned = true
                    runCatching { Tuner.clean() }
                }
            }

            // A profile pack update must reach an ALREADY-RUNNING daemon:
            // the hint re-evaluates and the engine re-reads profiles.json
            // (without it, a new catalog key would wait for the next switch).
            DaemonLink.configChanged()
            // start the service while the app is still foreground
            // (background FGS start would be rejected by the OS)
            maybeStartService()
            loadAll()
        }
    }

    private suspend fun loadAll() = withContext(Dispatchers.IO) {
        runCatching {
            val status = Tuner.status()
            val profiles = loadBundledProfiles().filter { !it.hidden }
            // Sequential: APatch su serializes anyway; three concurrent su
            // children can leave output pipes open and stall the UI.
            val cards = profiles.map { planCard(it) }
            _state.update {
                it.copy(
                    loading = false,
                    status = status,
                    cards = cards,
                    error = null,
                )
            }
        }.onFailure { e ->
            android.util.Log.w("SuryaProfiler", "loadAll failed: $e")
            _state.update {
                it.copy(
                    loading = false,
                    error = "Probe failed: ${e.message ?: e}" +
                        if (!Tuner.bridge.isRoot()) " (root not granted?)" else "",
                )
            }
        }
    }

    private fun loadBundledProfiles(): List<Profile> {
        val json = getApplication<Application>().assets
            .open(RootBridge.ASSET_PROFILES)
            .bufferedReader().use { it.readText() }
        return parseProfiles(JSONObject(json)).profiles
    }

    private suspend fun planCard(p: Profile): ProfileCard {
        val res = runCatching { Tuner.plan(p.id) }
        return ProfileCard(
            profile = p,
            plan = res.getOrNull(),
            planError = res.exceptionOrNull()?.message,
        )
    }

    internal suspend fun refreshPlans(): List<ProfileCard> =
        _state.value.cards.map { planCard(it.profile) }

    fun dismissReport() = _state.update { it.copy(report = null) }

    fun clearError() = _state.update { it.copy(error = null) }
}
