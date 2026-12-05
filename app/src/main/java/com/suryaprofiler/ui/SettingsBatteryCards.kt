package com.suryaprofiler.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

/** Read-only alerts + the optional animation-scale hold. */
@Composable
internal fun BatteryCareCard(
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
) {
    ElevatedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("Battery care", style = MaterialTheme.typography.titleMedium)
            Text(
                "Read-only telemetry: the daemon watches the battery it already samples. " +
                    "Animation scale is a captured hold and returns on Service OFF.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            ToggleRow(
                title = "Temperature warning",
                desc = "Notify when the battery reaches the limit; clears after 3 °C.",
                checked = tempWarn,
                onCheckedChange = onTempWarn,
            )
            if (tempWarn) {
                ChoiceRow(
                    values = listOf(42f, 45f, 48f),
                    selected = tempWarnC,
                    label = { "${it.toInt()} °C" },
                    onSelect = onTempWarnC,
                )
            }
            ToggleRow(
                title = "Screen-off drain alert",
                desc = "Report at 30 min off; notify at 60 min with at least 2% lost and the rate.",
                checked = drainAlert,
                onCheckedChange = onDrainAlert,
            )
            if (drainAlert) {
                ChoiceRow(
                    values = listOf(1f, 1.5f, 2f, 3f),
                    selected = drainAlertRate,
                    label = { "%.1f %%/h".format(it) },
                    onSelect = onDrainAlertRate,
                )
            }
            Text("Animation scale", style = MaterialTheme.typography.bodyMedium)
            listOf("off" to "Off (stock)", "75" to "0.75×", "50" to "0.5×").forEach { (id, label) ->
                Row(
                    Modifier
                        .fillMaxWidth()
                        .clickable { onAnimationScale(id) }
                        .padding(vertical = 2.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    RadioButton(
                        selected = animationScale == id,
                        onClick = { onAnimationScale(id) },
                    )
                    Text(label, style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
    }
}

/** Opt-in background-app hibernation (selected apps only). */
@Composable
internal fun HibernateCard(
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
) {
    var pickHibernate by remember { mutableStateOf(false) }
    var pickProtected by remember { mutableStateOf(false) }
    ElevatedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Text("Hibernate background apps", style = MaterialTheme.typography.titleMedium)
            Text(
                "A few minutes after screen-off, selected apps are closed while they are " +
                    "in the background. Foreground, visible, protected and charging periods " +
                    "are skipped. Nothing is restored; apps reopen normally.",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            ToggleRow(
                title = "Enable hibernation",
                desc = "Requires at least one selected app.",
                checked = hibernateApps,
                enabled = hibernatePkgs.isNotEmpty(),
                onCheckedChange = onHibernateApps,
            )
            if (hibernateApps) {
                ChoiceRow(
                    values = listOf(2, 5, 10, 15),
                    selected = hibernateMin,
                    label = { "$it min" },
                    onSelect = onHibernateMin,
                )
                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    TextButton(onClick = { onHibernateMode("kill") }) {
                        Text(if (hibernateMode == "kill") "● Background only" else "Background only")
                    }
                    TextButton(onClick = { onHibernateMode("stop") }) {
                        Text(if (hibernateMode == "stop") "● Stop app" else "Stop app")
                    }
                }
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    TextButton(onClick = { pickHibernate = true }) {
                        Text("Apps (${hibernatePkgs.size})")
                    }
                    TextButton(onClick = { pickProtected = true }) {
                        Text("Protected (${protectedApps.size})")
                    }
                }
            }
            ToggleRow(
                title = "Keep Wi-Fi on",
                desc = "Only if it was on when the screen went off; your own off stays off.",
                checked = wifiKeep,
                onCheckedChange = onWifiKeep,
            )
        }
    }
    if (pickHibernate) {
        AppPickerDialog(
            title = "Apps to hibernate",
            subtitle = "Only launchable user apps. Protected apps and the app in front are skipped.",
            selected = hibernatePkgs,
            onDismiss = { pickHibernate = false },
            onConfirm = onHibernatePkgs,
        )
    }
    if (pickProtected) {
        AppPickerDialog(
            title = "Protected apps",
            subtitle = "These apps are never hibernated.",
            selected = protectedApps,
            onDismiss = { pickProtected = false },
            onConfirm = onProtectedApps,
        )
    }
}

@Composable
private fun ToggleRow(
    title: String,
    desc: String,
    checked: Boolean,
    enabled: Boolean = true,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyMedium)
            Text(
                desc,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(checked = checked, enabled = enabled, onCheckedChange = onCheckedChange)
    }
}

@Composable
private fun <T> ChoiceRow(
    values: List<T>,
    selected: T,
    label: (T) -> String,
    onSelect: (T) -> Unit,
) {
    Row(horizontalArrangement = Arrangement.spacedBy(2.dp)) {
        values.forEach { value ->
            TextButton(onClick = { onSelect(value) }) {
                Text(if (value == selected) "● ${label(value)}" else label(value))
            }
        }
    }
}
