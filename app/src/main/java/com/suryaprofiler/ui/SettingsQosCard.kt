package com.suryaprofiler.ui

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier

/** Experimental stale MIUI `msm_performance` floor release row. */
@Composable
internal fun QosReleaseRow(checked: Boolean, onCheckedChange: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(
                "Release stale MIUI CPU floor (experimental)",
                style = MaterialTheme.typography.bodyMedium,
            )
            Text(
                "Writes only msm_performance.cpu_min_freq=0 after the floor has " +
                    "been high and unchanged for 60 s while idle, browsing or locked. " +
                    "Skipped for Game, video, camera, phone and split screen. MIUI may " +
                    "re-apply it on wake.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}
