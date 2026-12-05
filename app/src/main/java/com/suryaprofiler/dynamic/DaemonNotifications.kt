package com.suryaprofiler.dynamic

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import androidx.core.app.NotificationCompat
import com.suryaprofiler.MainActivity
import com.suryaprofiler.R

/**
 * Notification channels + builders for the foreground service.
 *
 * Responsibility: Android notification surface only.
 * Non-goals: lifecycle, daemon IO.
 *
 * Note: the channel id stays `automation` on purpose — renaming it would
 * orphan the existing channel in system settings.
 */
internal object DaemonNotifications {

    const val CHANNEL_ID = "automation"
    const val ALERT_CHANNEL_ID = "alerts"
    const val NOTIF_ID = 41
    const val ALERT_NOTIF_ID = 42

    fun createChannels(service: Service) {
        val nm = service.getSystemService(NotificationManager::class.java)
        val ch = NotificationChannel(
            CHANNEL_ID,
            "Service",
            NotificationManager.IMPORTANCE_MIN,
        ).apply {
            description = "Dynamic profile status (silent)"
            setShowBadge(false)
            enableVibration(false)
            setSound(null, null)
        }
        nm.createNotificationChannel(ch)
        val alerts = NotificationChannel(
            ALERT_CHANNEL_ID,
            "Battery alerts",
            NotificationManager.IMPORTANCE_DEFAULT,
        ).apply {
            description = "Battery temperature and screen-off drain warnings"
            setShowBadge(true)
        }
        nm.createNotificationChannel(alerts)
    }

    /** Posts one threshold alert; the daemon decides when it is due. */
    fun postAlert(context: android.content.Context, title: String, body: String) {
        val nm = context.getSystemService(NotificationManager::class.java) ?: return
        val openPi = PendingIntent.getActivity(
            context, 2,
            Intent(context, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val n = NotificationCompat.Builder(context, ALERT_CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_app)
            .setContentTitle(title)
            .setContentText(body)
            .setStyle(NotificationCompat.BigTextStyle().bigText(body))
            .setContentIntent(openPi)
            .setAutoCancel(true)
            .setPriority(NotificationCompat.PRIORITY_DEFAULT)
            .build()
        runCatching { nm.notify(ALERT_NOTIF_ID, n) }
    }

    fun buildServiceNotification(service: Service, status: String): Notification {
        val openPi = PendingIntent.getActivity(
            service, 0,
            Intent(service, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val stopPi = PendingIntent.getService(
            service, 1,
            Intent(service, DynamicProfileService::class.java)
                .setAction(DynamicProfileService.ACTION_STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        return NotificationCompat.Builder(service, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_app)
            .setContentTitle("Surya Profiler")
            .setContentText(status)
            .setOngoing(true)
            .setShowWhen(false)
            .setContentIntent(openPi)
            .addAction(0, "Turn off", stopPi)
            .setPriority(NotificationCompat.PRIORITY_MIN)
            .build()
    }

}
