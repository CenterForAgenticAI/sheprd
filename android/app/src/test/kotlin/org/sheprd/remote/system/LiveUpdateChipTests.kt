package org.sheprd.remote.system

import org.junit.Assert.assertEquals
import org.junit.Test

class LiveUpdateChipTests {
    @Test
    fun oneAgentShowsWorking() {
        assertEquals("Working", liveUpdateChipText(1))
    }

    @Test
    fun severalAgentsShowTheirCount() {
        assertEquals("3 busy", liveUpdateChipText(3))
    }

    @Test
    fun chipTextStaysShort() {
        assertEquals(true, liveUpdateChipText(42).length <= 7)
    }
}
