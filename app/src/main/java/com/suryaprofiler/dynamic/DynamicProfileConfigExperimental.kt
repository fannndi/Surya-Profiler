package com.suryaprofiler.dynamic

import com.suryaprofiler.config.AppConfig
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/**
 * Experimental release/boost settings split out of [DynamicProfileConfig]
 * to keep both files inside the production line budget. The flows live
 * here; the config class owns IO and calls [ExperimentalFlows.apply] on
 * every reload.
 */
internal object ExperimentalFlows {
    val qosRelease = MutableStateFlow(false)
    val qosReleaseAdaptive = MutableStateFlow(false)
    val stuneBoost = MutableStateFlow(false)
    val thermalAnticipation = MutableStateFlow(true)

    fun apply(cfg: AppConfig) {
        qosRelease.value = cfg.qosRelease
        qosReleaseAdaptive.value = cfg.qosReleaseAdaptive
        stuneBoost.value = cfg.stuneBoost
        thermalAnticipation.value = cfg.thermalAnticipation
    }
}

val DynamicProfileConfig.qosReleaseFlow: StateFlow<Boolean> get() = ExperimentalFlows.qosRelease
val DynamicProfileConfig.qosReleaseAdaptiveFlow: StateFlow<Boolean>
    get() = ExperimentalFlows.qosReleaseAdaptive
val DynamicProfileConfig.stuneBoostFlow: StateFlow<Boolean> get() = ExperimentalFlows.stuneBoost
val DynamicProfileConfig.thermalAnticipationFlow: StateFlow<Boolean>
    get() = ExperimentalFlows.thermalAnticipation

var DynamicProfileConfig.qosRelease: Boolean
    get() = ExperimentalFlows.qosRelease.value
    set(v) { put { it.put("qos_release", v) } }

var DynamicProfileConfig.qosReleaseAdaptive: Boolean
    get() = ExperimentalFlows.qosReleaseAdaptive.value
    set(v) { put { it.put("qos_release_adaptive", v) } }

var DynamicProfileConfig.stuneBoost: Boolean
    get() = ExperimentalFlows.stuneBoost.value
    set(v) { put { it.put("stune_boost", v) } }

var DynamicProfileConfig.thermalAnticipation: Boolean
    get() = ExperimentalFlows.thermalAnticipation.value
    set(v) { put { it.put("thermal_anticipation", v) } }
