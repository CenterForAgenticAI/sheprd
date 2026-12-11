package org.sheprd.remote.system

import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import org.sheprd.remote.R
import org.sheprd.remote.SheprdApp

/**
 * Optional Foreground Service keeping live socket alerts and ongoing Live Progress notifications
 * active in the background when the user enables Background Live Sync in Settings.
 */
class LiveSyncService : Service() {
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val app = SheprdApp.from(this)
        val notif = SheprdNotifications.buildLiveNotification(
            this,
            app.fleet.state.value,
            app.fleet.settings.value,
            // Nothing refreshes this copy, so it must not hold a Live Update chip.
            promote = false,
        )
            ?: NotificationCompat.Builder(this, SheprdNotifications.CHANNEL_LIVE)
                .setSmallIcon(R.drawable.ic_sheprd_tile)
                .setContentTitle("Sheprd connected")
                .setContentText("Watching your paired computers for questions and progress.")
                .setOngoing(true)
                .build()
        val fgsType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
        } else {
            0
        }
        try {
            ServiceCompat.startForeground(this, SERVICE_NOTIFICATION_ID, notif, fgsType)
            isRunning = true
        } catch (_: IllegalStateException) {
            // Android 12+ throws ForegroundServiceStartNotAllowedException (a subclass of
            // IllegalStateException) if the app transitioned to background before startForeground.
            isRunning = false
            stopSelf(startId)
            return START_NOT_STICKY
        }
        return START_STICKY
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        // Android 15 (targetSdk 35) enforces a 6-hour limit on dataSync foreground services and
        // throws RemoteServiceException unless the service stops itself in onTimeout.
        isRunning = false
        stopSelf(startId)
    }

    override fun onDestroy() {
        isRunning = false
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    companion object {
        private const val SERVICE_NOTIFICATION_ID = 4150

        @Volatile
        var isRunning: Boolean = false
            private set

        fun setRunning(context: Context, enabled: Boolean): Boolean {
            val intent = Intent(context, LiveSyncService::class.java)
            if (!enabled) {
                isRunning = false
                context.stopService(intent)
                return true
            }
            return try {
                ContextCompat.startForegroundService(context, intent)
                true
            } catch (_: IllegalStateException) {
                // Covers ForegroundServiceStartNotAllowedException (subclass of
                // IllegalStateException on API 31+) if invoked while backgrounded.
                isRunning = false
                false
            }
        }
    }
}
