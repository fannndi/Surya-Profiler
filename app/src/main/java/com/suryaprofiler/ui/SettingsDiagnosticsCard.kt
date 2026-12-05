package com.suryaprofiler.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.suryaprofiler.core.Status

/** Catalog/framework summary card (kept out of SettingsScreen for the budget). */
@Composable
internal fun SettingsDiagnosticsCard(status: Status?, version: String) {
    ElevatedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Diagnostics", style = MaterialTheme.typography.titleMedium)
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                FrameworkDot("thermal", status?.framework?.miThermald)
                FrameworkDot("perf", status?.framework?.perfHal)
                FrameworkDot("root", if (status?.root == true) "granted" else null)
            }
            status?.let { st ->
                Text(
                    "${st.catalog.total} nodes · ${st.catalog.free} free · " +
                        "${st.catalog.present} present",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Text(
                "SuryaProfiler $version · ${status?.device?.device ?: "surya"}",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
