package com.suryaprofiler.dynamic

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import com.suryaprofiler.core.Tuner
import kotlinx.coroutines.runBlocking

/**
 * Best-effort re-apply after reboot or an app update: MIUI may block boot
 * receivers unless the app is allowed in Autostart — then this simply never
 * fires. The binary is deployed first so an update cannot boot the stale
 * daemon from the previous APK.
 */
class DynamicProfileBootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED &&
            intent.action != Intent.ACTION_MY_PACKAGE_REPLACED
        ) {
            return
        }
        val pending = goAsync()
        Thread {
            try {
                val deployError = runBlocking { Tuner.deploy(context) }
                if (deployError != null) {
                    android.util.Log.w("SuryaProfiler", "boot deploy failed: $deployError")
                    return@Thread
                }
                val config = DynamicProfileConfig.get(context)
                if (config.restorePending) {
                    // A crash mid-OFF must finish the stock restore even if
                    // the user never reopens the app.
                    val report = runBlocking { Tuner.restore() }
                    if (report.ok) config.confirmServiceOff()
                }
                if (config.enabled) {
                    DynamicProfileService.start(context)
                }
            } finally {
                pending.finish()
            }
        }.start()
    }
}
