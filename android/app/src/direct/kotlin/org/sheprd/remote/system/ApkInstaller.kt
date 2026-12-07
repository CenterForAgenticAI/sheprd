package org.sheprd.remote.system

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.net.Uri
import android.os.Build
import android.provider.Settings
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.withContext
import java.io.File

/**
 * Direct-flavor in-app APK installer backed by Android's [PackageInstaller] session API.
 * Lives exclusively in `src/direct/` so the `play` flavor contains neither
 * `REQUEST_INSTALL_PACKAGES` nor unknown-sources installer bytecode.
 */
object ApkInstaller {
    const val canInstallInApp: Boolean = true

    private val _outcomes = MutableSharedFlow<ApkInstallOutcome>(extraBufferCapacity = 8)
    val outcomes: SharedFlow<ApkInstallOutcome> = _outcomes.asSharedFlow()

    fun canRequestInstalls(context: Context): Boolean =
        context.packageManager.canRequestPackageInstalls()

    fun openUnknownSourcesSettings(context: Context) {
        val intent = Intent(
            Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
            Uri.parse("package:${context.packageName}"),
        ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        context.startActivity(intent)
    }

    /**
     * Streams [apkFile] into a [PackageInstaller.Session] and commits it so Android shows
     * the system confirmation dialog. Returns the Android session id to match [outcomes].
     */
    suspend fun installApk(context: Context, apkFile: File): Int = withContext(Dispatchers.IO) {
        val installer = context.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
            setSize(apkFile.length())
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED)
            }
        }
        val sessionId = installer.createSession(params)
        var committed = false
        try {
            installer.openSession(sessionId).use { session ->
                apkFile.inputStream().use { input ->
                    session.openWrite("package.apk", 0, apkFile.length()).use { output ->
                        input.copyTo(output, bufferSize = 64 * 1024)
                        session.fsync(output)
                    }
                }
                val callbackIntent = Intent(context, ApkInstallReceiver::class.java).apply {
                    action = ACTION_INSTALL_RESULT
                }
                val flags = PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_MUTABLE
                val pending = PendingIntent.getBroadcast(context, sessionId, callbackIntent, flags)
                session.commit(pending.intentSender)
                committed = true
            }
            sessionId
        } catch (e: Exception) {
            if (!committed) {
                runCatching { installer.abandonSession(sessionId) }
            }
            throw e
        }
    }

    internal fun dispatch(outcome: ApkInstallOutcome) {
        _outcomes.tryEmit(outcome)
    }

    internal const val ACTION_INSTALL_RESULT = "org.sheprd.remote.action.APK_INSTALL_RESULT"
}

class ApkInstallReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != ApkInstaller.ACTION_INSTALL_RESULT) return
        val sessionId = intent.getIntExtra(PackageInstaller.EXTRA_SESSION_ID, -1)
        val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
        val rawMessage = intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)

        when (status) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val confirm = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                } else {
                    @Suppress("DEPRECATION")
                    intent.getParcelableExtra(Intent.EXTRA_INTENT)
                }
                if (confirm != null) {
                    confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    runCatching { context.startActivity(confirm) }
                        .onSuccess { ApkInstaller.dispatch(ApkInstallOutcome.PendingConfirmation(sessionId)) }
                        .onFailure { e ->
                            ApkInstaller.dispatch(
                                ApkInstallOutcome.Failed(sessionId, e.message ?: "Could not open Android installer."),
                            )
                        }
                } else {
                    ApkInstaller.dispatch(
                        ApkInstallOutcome.Failed(sessionId, "Android did not return an install prompt."),
                    )
                }
            }

            PackageInstaller.STATUS_SUCCESS -> {
                ApkInstaller.dispatch(ApkInstallOutcome.Succeeded(sessionId))
            }

            PackageInstaller.STATUS_FAILURE_ABORTED -> {
                ApkInstaller.dispatch(ApkInstallOutcome.Cancelled(sessionId))
            }

            PackageInstaller.STATUS_FAILURE_CONFLICT -> {
                ApkInstaller.dispatch(
                    ApkInstallOutcome.Failed(
                        sessionId,
                        "App signature or version conflicts with the installed copy. Uninstall the existing build first if it was signed with a different key.",
                    ),
                )
            }

            PackageInstaller.STATUS_FAILURE_STORAGE -> {
                ApkInstaller.dispatch(ApkInstallOutcome.Failed(sessionId, "Not enough free storage to install this APK."))
            }

            PackageInstaller.STATUS_FAILURE_INCOMPATIBLE -> {
                ApkInstaller.dispatch(ApkInstallOutcome.Failed(sessionId, "This APK is not compatible with this Android device."))
            }

            PackageInstaller.STATUS_FAILURE_INVALID -> {
                ApkInstaller.dispatch(ApkInstallOutcome.Failed(sessionId, "The downloaded APK is invalid or corrupted."))
            }

            PackageInstaller.STATUS_FAILURE_BLOCKED -> {
                ApkInstaller.dispatch(ApkInstallOutcome.Failed(sessionId, "Installation was blocked by Android device policy."))
            }

            else -> {
                val detail = rawMessage?.takeIf { it.isNotBlank() } ?: "Installation failed (status $status)."
                ApkInstaller.dispatch(ApkInstallOutcome.Failed(sessionId, detail))
            }
        }
    }
}
