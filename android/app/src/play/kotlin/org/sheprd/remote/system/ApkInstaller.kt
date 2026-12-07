package org.sheprd.remote.system

import android.content.Context
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import java.io.File

/**
 * Play Store flavor stub: omits `REQUEST_INSTALL_PACKAGES` and in-app APK installation
 * to comply with Google Play policy. Shared `.apk` links open the relay install page in the
 * browser or share the downloaded file instead.
 */
object ApkInstaller {
    const val canInstallInApp: Boolean = false

    private val _outcomes = MutableSharedFlow<ApkInstallOutcome>()
    val outcomes: SharedFlow<ApkInstallOutcome> = _outcomes.asSharedFlow()

    fun canRequestInstalls(@Suppress("UNUSED_PARAMETER") context: Context): Boolean = false

    fun openUnknownSourcesSettings(@Suppress("UNUSED_PARAMETER") context: Context) = Unit

    suspend fun installApk(
        @Suppress("UNUSED_PARAMETER") context: Context,
        @Suppress("UNUSED_PARAMETER") apkFile: File,
    ): Int = throw UnsupportedOperationException("In-app APK installation is disabled in Play Store builds.")
}
