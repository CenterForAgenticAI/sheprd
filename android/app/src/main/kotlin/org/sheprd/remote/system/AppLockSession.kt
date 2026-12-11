package org.sheprd.remote.system

/**
 * Whether the person passed the biometric app lock in this process. It lives in
 * memory only, never in saved instance state, so a rotation keeps the app
 * unlocked while a restore after process death asks again. Only a passed check
 * counts: the lock being off, or settings not loaded yet, never does.
 */
class AppLockSession {
    @Volatile
    private var passed = false

    /** Whether a screen created now may show the app without asking. */
    fun startsUnlocked(lockRequired: Boolean): Boolean = !lockRequired || passed

    /** Records a biometric check's outcome. */
    fun checked(passed: Boolean) {
        this.passed = passed
    }

    /** The app left the foreground, or the lock was turned off: the next lock asks again. */
    fun forget() {
        passed = false
    }

    companion object {
        /** The app's session, shared by every activity of the process. */
        val shared = AppLockSession()
    }
}
