package com.suryaprofiler.ui

import android.os.PowerManager
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import com.suryaprofiler.core.PrivacyStatus
import com.suryaprofiler.core.Status

/**
 * Settings: permissions/background checklist, the privacy system-mod card
 * (FLAG_SECURE + developer-options spoof) and the R&D switches. Turning the
 * service off (on Home/tile) restores stock; the system mod is separate.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(
    status: Status?,
    serviceRunning: Boolean,
    customThermal: Boolean,
    onCustomThermal: (Boolean) -> Unit,
    freqFloorAudit: Boolean,
    onFreqFloorAudit: (Boolean) -> Unit,
    qosRelease: Boolean,
    onQosRelease: (Boolean) -> Unit,
    qosReleaseAdaptive: Boolean,
    onQosReleaseAdaptive: (Boolean) -> Unit,
    stuneBoost: Boolean,
    onStuneBoost: (Boolean) -> Unit,
    threadAffinity: Boolean,
    onThreadAffinity: (Boolean) -> Unit,
    displayScale: String,
    onDisplayScale: (String) -> Unit,
    tempWarn: Boolean,
    tempWarnC: Float,
    onTempWarn: (Boolean) -> Unit,
    onTempWarnC: (Float) -> Unit,
    drainAlert: Boolean,
    drainAlertRate: Float,
    onDrainAlert: (Boolean) -> Unit,
    onDrainAlertRate: (Float) -> Unit,
    animationScale: String,
    onAnimationScale: (String) -> Unit,
    hibernateApps: Boolean,
    onHibernateApps: (Boolean) -> Unit,
    hibernateMin: Int,
    onHibernateMin: (Int) -> Unit,
    hibernateMode: String,
    onHibernateMode: (String) -> Unit,
    hibernatePkgs: Set<String>,
    onHibernatePkgs: (Set<String>) -> Unit,
    protectedApps: Set<String>,
    onProtectedApps: (Set<String>) -> Unit,
    wifiKeep: Boolean,
    onWifiKeep: (Boolean) -> Unit,
    rndInputSuspend: Boolean,
    onRndInputSuspend: (Boolean) -> Unit,
    privacy: PrivacyStatus?,
    privacyBusy: Boolean,
    privacyError: String?,
    hideDevOptions: Boolean,
    devHideApps: Set<String>,
    onPrivacyInstall: () -> Unit,
    onPrivacyRemove: () -> Unit,
    onPrivacyApply: () -> Unit,
    onPrivacyUnapply: () -> Unit,
    onPrivacyReboot: () -> Unit,
    onHideDevOptions: (Boolean) -> Unit,
    onDevHideApps: (Set<String>) -> Unit,
    onPrivacyRefresh: () -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val version = remember {
        runCatching {
            context.packageManager.getPackageInfo(context.packageName, 0).versionName
        }.getOrNull() ?: "?"
    }
    var ignoringBattery by remember { mutableStateOf<Boolean?>(null) }
    fun refreshBattery() {
        ignoringBattery = runCatching {
            context.getSystemService(PowerManager::class.java)
                ?.isIgnoringBatteryOptimizations(context.packageName)
        }.getOrNull()
    }
    LaunchedEffect(Unit) {
        refreshBattery()
        onPrivacyRefresh()
    }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { refreshBattery() }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text("Settings") },
                navigationIcon = {
                    IconButton(onClick = onBack) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back")
                    }
                },
            )
        },
    ) { padding ->
        Column(
            Modifier
                .fillMaxSize()
                .padding(padding)
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            ElevatedCard(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Background", style = MaterialTheme.typography.titleMedium)
                    SetupRow(
                        title = "Root",
                        subtitle = "Required — tuning goes through su",
                        ok = status?.root,
                    )
                    SetupRow(
                        title = "MIUI Autostart",
                        subtitle = "Keeps the service alive",
                        ok = null,
                        actionLabel = "Open",
                        onAction = { openMiuiAutostart(context) },
                    )
                    SetupRow(
                        title = "Battery saver: no restrictions",
                        subtitle = if (ignoringBattery == true) {
                            "Exempt from Doze/App Standby"
                        } else {
                            "App info → Battery saver → No restrictions"
                        },
                        ok = ignoringBattery,
                        actionLabel = if (ignoringBattery == false) "Allow" else null,
                        onAction = if (ignoringBattery == false) {
                            { requestBatteryExemption(context) }
                        } else {
                            null
                        },
                    )
                }
            }
            PrivacyCard(
                privacy = privacy,
                privacyBusy = privacyBusy,
                privacyError = privacyError,
                hideDevOptions = hideDevOptions,
                devHideApps = devHideApps,
                onPrivacyInstall = onPrivacyInstall,
                onPrivacyRemove = onPrivacyRemove,
                onPrivacyApply = onPrivacyApply,
                onPrivacyUnapply = onPrivacyUnapply,
                onPrivacyReboot = onPrivacyReboot,
                onHideDevOptions = onHideDevOptions,
                onDevHideApps = onDevHideApps,
            )

            ElevatedCard(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text("Advanced (R&D)", style = MaterialTheme.typography.titleMedium)
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text("Custom thermal profiles", style = MaterialTheme.typography.bodyMedium)
                            Text(
                                "Follow the active Device Profile (balance, game, power save, " +
                                    "sleep). Off = stock MIUI thermal. Service OFF removes the " +
                                    "custom config and restores stock.",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = customThermal,
                            onCheckedChange = onCustomThermal,
                        )
                    }
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text("Freq floor audit", style = MaterialTheme.typography.bodyMedium)
                            Text(
                                "Keeps the active profile's CPU floor: if something " +
                                    "else pins the frequency high with no activity, the " +
                                    "daemon re-asserts it and logs who did. Yields to " +
                                    "MIUI performance mode.",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = freqFloorAudit,
                            onCheckedChange = onFreqFloorAudit,
                        )
                    }
                    QosReleaseRow(
                        qosRelease,
                        qosReleaseAdaptive,
                        onQosRelease,
                        onQosReleaseAdaptive,
                    )
                    StuneBoostRow(stuneBoost, onStuneBoost)
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text("Thread placement", style = MaterialTheme.typography.bodyMedium)
                            Text(
                                "Pins the main/render threads (Unity/Unreal) of Game-mapped " +
                                    "apps to the big cores while they are in front. Restored on " +
                                    "leave, screen off, lock and Service OFF. Experimental.",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = threadAffinity,
                            onCheckedChange = onThreadAffinity,
                        )
                    }
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text("Suspend charger input", style = MaterialTheme.typography.bodyMedium)
                            Text(
                                "Writes input_suspend=1 while the service is on. The " +
                                    "device runs on battery and charging resumes on Service OFF. " +
                                    "For experiments only.",
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = rndInputSuspend,
                            onCheckedChange = onRndInputSuspend,
                            enabled = serviceRunning,
                        )
                    }
                }
            }

            DisplayScaleCard(displayScale, onDisplayScale)
            BatteryCareCard(
                tempWarn = tempWarn,
                tempWarnC = tempWarnC,
                onTempWarn = onTempWarn,
                onTempWarnC = onTempWarnC,
                drainAlert = drainAlert,
                drainAlertRate = drainAlertRate,
                onDrainAlert = onDrainAlert,
                onDrainAlertRate = onDrainAlertRate,
                animationScale = animationScale,
                onAnimationScale = onAnimationScale,
            )
            HibernateCard(
                hibernateApps = hibernateApps,
                onHibernateApps = onHibernateApps,
                hibernateMin = hibernateMin,
                onHibernateMin = onHibernateMin,
                hibernateMode = hibernateMode,
                onHibernateMode = onHibernateMode,
                hibernatePkgs = hibernatePkgs,
                onHibernatePkgs = onHibernatePkgs,
                protectedApps = protectedApps,
                onProtectedApps = onProtectedApps,
                wifiKeep = wifiKeep,
                onWifiKeep = onWifiKeep,
            )

            SettingsDiagnosticsCard(status, version)
            Spacer(Modifier.size(16.dp))
        }
    }
}
