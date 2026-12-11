package com.suryaprofiler.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/** Experimental stale MIUI `msm_performance` floor release rows. */
@Composable
internal fun QosReleaseRow(
    checked: Boolean,
    adaptive: Boolean,
    onCheckedChange: (Boolean) -> Unit,
    onAdaptiveChange: (Boolean) -> Unit,
) {
    Column(
        Modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(
                    "Release stale MIUI CPU floor (experimental)",
                    style = MaterialTheme.typography.bodyMedium,
                )
                Text(
                    "Writes only msm_performance.cpu_min_freq=0 after the floor has " +
                        "been high for 60 s (safe) or 3 s after the last touch (adaptive) " +
                        "while idle, browsing or locked. Skipped for Game, video, camera, " +
                        "phone and split screen. MIUI may re-apply it on wake.",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Switch(checked = checked, onCheckedChange = onCheckedChange)
        }
        if (checked) {
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text(
                        "Adaptive: release 3 s after the last touch",
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Text(
                        "Uses the touchscreen IRQ and PSI CPU pressure; keeps MIUI's " +
                            "boost while you touch the screen or the CPU is busy. Falls " +
                            "back to the 60 s safe grace if the signals are unavailable.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                Switch(checked = adaptive, onCheckedChange = onAdaptiveChange)
            }
        }
    }
}

/** Experimental opt-in schedtune touch boost (idle/browse only). */
@Composable
internal fun StuneBoostRow(checked: Boolean, onCheckedChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(
                "Schedtune touch boost (experimental)",
                style = MaterialTheme.typography.bodyMedium,
            )
            Text(
                "Raises /dev/stune/top-app/schedtune.boost while you touch the screen " +
                    "in idle/browse use so frequency follows the UI load instead of a " +
                    "floor; released 3 s after the last touch. Skipped for Game, video, " +
                    "camera, phone, split and MIUI's own boosts. Default off.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}

/** Thermal anticipation for the Game profile (pre-trip cap modulation). */
@Composable
internal fun ThermalAnticipationRow(checked: Boolean, onCheckedChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(
                "Thermal anticipation (Game)",
                style = MaterialTheme.typography.bodyMedium,
            )
            Text(
                "While a Game-mapped app runs hot, steps the big-cluster cap down " +
                    "up to two OPPs before MIUI's thermal trip and walks it back as " +
                    "the battery cools. Restores the profile cap on leave, screen " +
                    "off and any lost signal. Default on.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}

/** Opt-in thread placement row (moved out of the 300-line Settings screen). */
@Composable
internal fun ThreadPlacementRow(checked: Boolean, onCheckedChange: (Boolean) -> Unit) {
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
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}

/** R&D charger-input suspend row (moved out of the 300-line Settings screen). */
@Composable
internal fun SuspendChargerRow(checked: Boolean, onCheckedChange: (Boolean) -> Unit, enabled: Boolean) {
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
        Switch(checked = checked, onCheckedChange = onCheckedChange, enabled = enabled)
    }
}
