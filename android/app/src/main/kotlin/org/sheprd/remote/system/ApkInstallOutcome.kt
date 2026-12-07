package org.sheprd.remote.system

/** Status events reported during an in-app APK installation session. */
sealed class ApkInstallOutcome {
    abstract val sessionId: Int

    data class PendingConfirmation(override val sessionId: Int) : ApkInstallOutcome()
    data class Succeeded(override val sessionId: Int) : ApkInstallOutcome()
    data class Cancelled(override val sessionId: Int) : ApkInstallOutcome()
    data class Failed(override val sessionId: Int, val message: String) : ApkInstallOutcome()
}
