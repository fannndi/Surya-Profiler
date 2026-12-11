package com.suryaprofiler.config

import com.suryaprofiler.protocol.ProfileId
import com.suryaprofiler.protocol.strOrNull
import org.json.JSONArray
import org.json.JSONObject

/** Pure schema-3 config model. No Android imports, so it is JVM-testable. */
data class AppConfig(
    val enabled: Boolean = true,
    val dynamic: Boolean = true,
    val customThermal: Boolean = true,
    val baseProfile: ProfileId = ProfileId.BALANCE,
    val appMap: Map<String, ProfileId> = emptyMap(),
    val rndInputSuspend: Boolean = false,
    val restorePending: Boolean = false,
    /** Freq floor audit sentinel (auto re-assert of a drifted CPU floor). */
    val freqFloorAudit: Boolean = true,
    /** Experimental: release a stale MIUI msm_performance CPU floor. */
    val qosRelease: Boolean = false,
    /** Adaptive release: 3 s touch quiet + low PSI instead of the 60 s grace. */
    val qosReleaseAdaptive: Boolean = false,
    /** Experimental opt-in: schedtune touch boost in idle/browse use. */
    val stuneBoost: Boolean = false,
    /** Thermal anticipation (Game only): pre-trip big-cap modulation. */
    val thermalAnticipation: Boolean = true,
    /** Opt-in thread placement for apps mapped to Game (default off). */
    val threadAffinity: Boolean = false,
    /** Per-app render scale (`cmd game downscale`); canonical ratio strings. */
    val appDownscale: Map<String, String> = emptyMap(),
    /** Optional system-wide display preset (`off`, `hd`, `80`, ...). */
    val displayScale: String = "off",
    /** Daemon log level (error|warn|info|debug); null = env/default. */
    val logLevel: String? = null,
    /** Per-app Developer options / adb spoof (default off). */
    val hideDevOptions: Boolean = false,
    /** Packages protected by the developer-options spoof. */
    val devHideApps: Set<String> = emptySet(),
    /** Battery temperature warning (read-only telemetry). */
    val tempWarn: Boolean = false,
    val tempWarnC: Float = 45f,
    /** Screen-off drain report + high-drain notification. */
    val drainAlert: Boolean = false,
    val drainAlertRate: Float = 1.5f,
    /** Optional system animation scale: `off`, `75`, `50`. */
    val animationScale: String = "off",
    /** Opt-in background-app hibernation after screen-off. */
    val hibernateApps: Boolean = false,
    val hibernateMin: Int = 5,
    val hibernateMode: String = "kill",
    val hibernatePkgs: Set<String> = emptySet(),
    val protectedApps: Set<String> = emptySet(),
    /** Keep Wi-Fi on while the screen is off (only if it was on at screen-off). */
    val wifiKeep: Boolean = false,
)

/**
 * The single encoder/decoder for `config.json`.
 *
 * Compatibility:
 * - schema-1 `app_profiles[pkg].profile` is folded into `app_map`;
 * - unknown keys are dropped on write;
 * - unknown profile ids are ignored (never reach the engine).
 */
object ConfigCodec {
    const val SCHEMA = 3

    fun decode(json: JSONObject): AppConfig {
        val base = ProfileId.from(json.optString("base_profile"))
            ?.takeIf { it.isUser } ?: ProfileId.BALANCE

        val map = linkedMapOf<String, ProfileId>()
        json.optJSONObject("app_map")?.let { obj ->
            obj.keys().forEach { pkg ->
                ProfileId.from(obj.optString(pkg))
                    ?.takeIf { it.isUser }
                    ?.let { map[pkg] = it }
            }
        }
        // Legacy schema-1 mirror: the extended schema-1 record wins when both
        // keys exist (matches the migration contract and its test).
        json.optJSONObject("app_profiles")?.let { obj ->
            obj.keys().forEach { pkg ->
                ProfileId.from(obj.optJSONObject(pkg)?.optString("profile"))
                    ?.takeIf { it.isUser }
                    ?.let { map[pkg] = it }
            }
        }

        return AppConfig(
            enabled = json.optBoolean("enabled", true),
            dynamic = json.optBoolean("dynamic", true),
            customThermal = json.optBoolean("custom_thermal", true),
            baseProfile = base,
            appMap = map,
            rndInputSuspend = json.optBoolean("rnd_input_suspend", false),
            restorePending = json.optBoolean("restore_pending", false),
            freqFloorAudit = json.optBoolean("freq_floor_audit", true),
            qosRelease = json.optBoolean("qos_release", false),
            qosReleaseAdaptive = json.optBoolean("qos_release_adaptive", false),
            stuneBoost = json.optBoolean("stune_boost", false),
            thermalAnticipation = json.optBoolean("thermal_anticipation", true),
            threadAffinity = json.optBoolean("thread_affinity", false),
            appDownscale = json.optJSONObject("app_downscale")?.let { obj ->
                buildMap {
                    obj.keys().forEach { pkg ->
                        obj.optString(pkg).takeIf { it.isNotBlank() }?.let { put(pkg, it) }
                    }
                }
            } ?: emptyMap(),
            displayScale = json.optString("display_scale", "off").ifBlank { "off" },
            logLevel = json.strOrNull("log_level"),
            hideDevOptions = json.optBoolean("hide_dev_options", false),
            devHideApps = json.optJSONArray("dev_hide_apps")?.let { arr ->
                buildSet {
                    for (i in 0 until arr.length()) {
                        arr.optString(i).takeIf { it.isNotBlank() }?.let(::add)
                    }
                }
            } ?: emptySet(),
            tempWarn = json.optBoolean("temp_warn", false),
            tempWarnC = json.optDouble("temp_warn_c", 45.0).toFloat(),
            drainAlert = json.optBoolean("drain_alert", false),
            drainAlertRate = json.optDouble("drain_alert_rate", 1.5).toFloat(),
            animationScale = json.optString("animation_scale", "off").ifBlank { "off" },
            hibernateApps = json.optBoolean("hibernate_apps", false),
            hibernateMin = json.optInt("hibernate_min", 5).coerceIn(2, 60),
            hibernateMode = json.optString("hibernate_mode", "kill")
                .let { if (it == "stop") "stop" else "kill" },
            hibernatePkgs = json.optJSONArray("hibernate_pkgs")?.let { arr ->
                buildSet {
                    for (i in 0 until arr.length()) {
                        arr.optString(i).takeIf { it.isNotBlank() }?.let(::add)
                    }
                }
            } ?: emptySet(),
            protectedApps = json.optJSONArray("protected_apps")?.let { arr ->
                buildSet {
                    for (i in 0 until arr.length()) {
                        arr.optString(i).takeIf { it.isNotBlank() }?.let(::add)
                    }
                }
            } ?: emptySet(),
            wifiKeep = json.optBoolean("wifi_keep", false),
        )
    }

    fun encode(config: AppConfig): JSONObject = JSONObject()
        .put("schema", SCHEMA)
        .put("enabled", config.enabled)
        .put("dynamic", config.dynamic)
        .put("custom_thermal", config.customThermal)
        .put("base_profile", config.baseProfile.wire)
        .put("app_map", JSONObject().also { out ->
            for ((pkg, profile) in config.appMap) out.put(pkg, profile.wire)
        })
        .put("rnd_input_suspend", config.rndInputSuspend)
        .put("restore_pending", config.restorePending)
        .put("freq_floor_audit", config.freqFloorAudit)
        .put("qos_release", config.qosRelease)
        .put("qos_release_adaptive", config.qosReleaseAdaptive)
        .put("stune_boost", config.stuneBoost)
        .put("thermal_anticipation", config.thermalAnticipation)
        .put("thread_affinity", config.threadAffinity)
        .put("app_downscale", JSONObject().also { out ->
            for ((pkg, ratio) in config.appDownscale) out.put(pkg, ratio)
        })
        .put("display_scale", config.displayScale)
        .putOpt("log_level", config.logLevel)
        .put("hide_dev_options", config.hideDevOptions)
        .put("dev_hide_apps", JSONArray().also { arr ->
            config.devHideApps.sorted().forEach { arr.put(it) }
        })
        .put("temp_warn", config.tempWarn)
        .put("temp_warn_c", config.tempWarnC.toDouble())
        .put("drain_alert", config.drainAlert)
        .put("drain_alert_rate", config.drainAlertRate.toDouble())
        .put("animation_scale", config.animationScale)
        .put("hibernate_apps", config.hibernateApps)
        .put("hibernate_min", config.hibernateMin)
        .put("hibernate_mode", config.hibernateMode)
        .put("hibernate_pkgs", JSONArray().also { arr ->
            config.hibernatePkgs.sorted().forEach { arr.put(it) }
        })
        .put("protected_apps", JSONArray().also { arr ->
            config.protectedApps.sorted().forEach { arr.put(it) }
        })
        .put("wifi_keep", config.wifiKeep)
}
