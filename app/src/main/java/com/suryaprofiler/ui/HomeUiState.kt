package com.suryaprofiler.ui

import com.suryaprofiler.core.ApplyReport
import com.suryaprofiler.core.Plan
import com.suryaprofiler.core.PrivacyStatus
import com.suryaprofiler.core.Profile
import com.suryaprofiler.core.Status

/**
 * UI state shapes for the Home screen (kept separate from the ViewModel so
 * the state contract is greppable on its own).
 */

data class ProfileCard(
    val profile: Profile,
    val plan: Plan?,
    val planError: String? = null,
)

data class HomeUiState(
    val loading: Boolean = true,
    val status: Status? = null,
    val cards: List<ProfileCard> = emptyList(),
    /** Profile id (or "service-off") while a root action runs. */
    val busy: String? = null,
    val error: String? = null,
    val report: ApplyReport? = null,
    val confirmServiceOff: Boolean = false,
    // --- service mirror ---
    val serviceEnabled: Boolean = false,
    val serviceRunning: Boolean = false,
    val serviceReason: String? = null,
    /** Dynamic Profile switch (mapped apps auto-override the base). */
    val dynamicEnabled: Boolean = true,
    /** Per-profile MIUI thermal takeover (stock map remains fallback). */
    val customThermal: Boolean = true,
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
    /** Opt-in thread placement for apps mapped to Game. */
    val threadAffinity: Boolean = false,
    /** Global display preset (`off`, `hd`, `80`, ...). */
    val displayScale: String = "off",
    /** Battery temperature warning (read-only telemetry). */
    val tempWarn: Boolean = false,
    val tempWarnC: Float = 45f,
    /** Screen-off drain report + high-drain notification. */
    val drainAlert: Boolean = false,
    val drainAlertRate: Float = 1.5f,
    /** Optional system animation scale (`off`, `75`, `50`). */
    val animationScale: String = "off",
    /** Opt-in background-app hibernation. */
    val hibernateApps: Boolean = false,
    val hibernateMin: Int = 5,
    val hibernateMode: String = "kill",
    val hibernatePkgs: Set<String> = emptySet(),
    val protectedApps: Set<String> = emptySet(),
    /** Keep Wi-Fi on while the screen is off. */
    val wifiKeep: Boolean = false,
    /** R&D: suspend charger input while the service is on. */
    val rndInputSuspend: Boolean = false,
    val mappedCount: Int = 0,
    // --- privacy / anti-detection ---
    val privacy: PrivacyStatus? = null,
    val privacyBusy: Boolean = false,
    val privacyError: String? = null,
    val hideDevOptions: Boolean = false,
    val devHideApps: Set<String> = emptySet(),
) {
    val canAct: Boolean get() = !loading && busy == null
}
