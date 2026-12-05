package com.suryaprofiler.dynamic

import com.suryaprofiler.config.AppConfig
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import org.json.JSONArray

/**
 * Battery/heat settings split out of [DynamicProfileConfig] to keep both
 * files inside the production line budget. The flows live here; the config
 * class owns IO and calls [BatteryFlows.apply] on every reload.
 */
internal object BatteryFlows {
    val tempWarn = MutableStateFlow(false)
    val tempWarnC = MutableStateFlow(45f)
    val drainAlert = MutableStateFlow(false)
    val drainAlertRate = MutableStateFlow(1.5f)
    val animationScale = MutableStateFlow("off")
    val hibernateApps = MutableStateFlow(false)
    val hibernateMin = MutableStateFlow(5)
    val hibernateMode = MutableStateFlow("kill")
    val hibernatePkgs = MutableStateFlow<Set<String>>(emptySet())
    val protectedApps = MutableStateFlow<Set<String>>(emptySet())
    val wifiKeep = MutableStateFlow(false)

    fun apply(cfg: AppConfig) {
        tempWarn.value = cfg.tempWarn
        tempWarnC.value = cfg.tempWarnC
        drainAlert.value = cfg.drainAlert
        drainAlertRate.value = cfg.drainAlertRate
        animationScale.value = cfg.animationScale
        hibernateApps.value = cfg.hibernateApps
        hibernateMin.value = cfg.hibernateMin
        hibernateMode.value = cfg.hibernateMode
        hibernatePkgs.value = cfg.hibernatePkgs
        protectedApps.value = cfg.protectedApps
        wifiKeep.value = cfg.wifiKeep
    }
}

val DynamicProfileConfig.tempWarnFlow: StateFlow<Boolean> get() = BatteryFlows.tempWarn
val DynamicProfileConfig.tempWarnCFlow: StateFlow<Float> get() = BatteryFlows.tempWarnC
val DynamicProfileConfig.drainAlertFlow: StateFlow<Boolean> get() = BatteryFlows.drainAlert
val DynamicProfileConfig.drainAlertRateFlow: StateFlow<Float> get() = BatteryFlows.drainAlertRate
val DynamicProfileConfig.animationScaleFlow: StateFlow<String> get() = BatteryFlows.animationScale
val DynamicProfileConfig.hibernateAppsFlow: StateFlow<Boolean> get() = BatteryFlows.hibernateApps
val DynamicProfileConfig.hibernateMinFlow: StateFlow<Int> get() = BatteryFlows.hibernateMin
val DynamicProfileConfig.hibernateModeFlow: StateFlow<String> get() = BatteryFlows.hibernateMode
val DynamicProfileConfig.hibernatePkgsFlow: StateFlow<Set<String>> get() = BatteryFlows.hibernatePkgs
val DynamicProfileConfig.protectedAppsFlow: StateFlow<Set<String>> get() = BatteryFlows.protectedApps
val DynamicProfileConfig.wifiKeepFlow: StateFlow<Boolean> get() = BatteryFlows.wifiKeep

val DynamicProfileConfig.tempWarnC: Float
    get() = BatteryFlows.tempWarnC.value

val DynamicProfileConfig.drainAlertRate: Float
    get() = BatteryFlows.drainAlertRate.value

val DynamicProfileConfig.hibernatePkgs: Set<String>
    get() = BatteryFlows.hibernatePkgs.value

val DynamicProfileConfig.protectedApps: Set<String>
    get() = BatteryFlows.protectedApps.value

var DynamicProfileConfig.tempWarn: Boolean
    get() = BatteryFlows.tempWarn.value
    set(v) { put { it.put("temp_warn", v) } }

var DynamicProfileConfig.drainAlert: Boolean
    get() = BatteryFlows.drainAlert.value
    set(v) { put { it.put("drain_alert", v) } }

var DynamicProfileConfig.animationScale: String
    get() = BatteryFlows.animationScale.value
    set(v) { put { it.put("animation_scale", v) } }

var DynamicProfileConfig.hibernateApps: Boolean
    get() = BatteryFlows.hibernateApps.value
    set(v) { put { it.put("hibernate_apps", v) } }

var DynamicProfileConfig.hibernateMin: Int
    get() = BatteryFlows.hibernateMin.value
    set(v) { put { it.put("hibernate_min", v.coerceIn(2, 60)) } }

var DynamicProfileConfig.hibernateMode: String
    get() = BatteryFlows.hibernateMode.value
    set(v) { put { it.put("hibernate_mode", if (v == "stop") "stop" else "kill") } }

var DynamicProfileConfig.wifiKeep: Boolean
    get() = BatteryFlows.wifiKeep.value
    set(v) { put { it.put("wifi_keep", v) } }

fun DynamicProfileConfig.setTempWarnC(v: Float): Boolean =
    put { it.put("temp_warn_c", v.toDouble()) }

fun DynamicProfileConfig.setDrainAlertRate(v: Float): Boolean =
    put { it.put("drain_alert_rate", v.toDouble()) }

fun DynamicProfileConfig.setHibernatePkgs(apps: Set<String>): Boolean = put { json ->
    json.put("hibernate_pkgs", JSONArray().also { arr ->
        apps.map { it.trim() }.filter { it.isNotEmpty() }.sorted().forEach { arr.put(it) }
    })
}

fun DynamicProfileConfig.setProtectedApps(apps: Set<String>): Boolean = put { json ->
    json.put("protected_apps", JSONArray().also { arr ->
        apps.map { it.trim() }.filter { it.isNotEmpty() }.sorted().forEach { arr.put(it) }
    })
}
