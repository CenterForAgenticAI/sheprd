package org.sheprd.remote.system

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AppLockSessionTests {
    @Test
    fun `a new process asks once the lock is required`() {
        assertFalse(AppLockSession().startsUnlocked(lockRequired = true))
    }

    @Test
    fun `the lock being off or settings not loaded yet never counts as an unlock`() {
        val session = AppLockSession()
        // The settings flow starts with the lock off; the screen shows unlocked...
        assertTrue(session.startsUnlocked(lockRequired = false))
        // ...but once the saved setting turns it on, the person is still asked.
        assertFalse(session.startsUnlocked(lockRequired = true))
    }

    @Test
    fun `a passed check keeps a recreated screen unlocked, as after a rotation`() {
        val session = AppLockSession()
        session.checked(passed = true)
        assertTrue(session.startsUnlocked(lockRequired = true))
    }

    @Test
    fun `a failed check, leaving the foreground, or turning the lock off asks again`() {
        val session = AppLockSession()
        session.checked(passed = false)
        assertFalse(session.startsUnlocked(lockRequired = true))
        session.checked(passed = true)
        session.forget()
        assertFalse(session.startsUnlocked(lockRequired = true))
    }
}
