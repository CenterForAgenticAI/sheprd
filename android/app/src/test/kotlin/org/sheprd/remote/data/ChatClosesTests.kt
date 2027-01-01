package org.sheprd.remote.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.PaneKey

class ChatClosesTests {
    private val closes = ChatCloses()
    private val key = PaneKey("mac", "core:t1")
    private val target = ChatCloses.Target("w1", "tab", "e1")
    private fun begin(pane: PaneKey = key) = checkNotNull(closes.begin(pane, "Chat", target, 0))

    @Test
    fun undoAndRecloseIgnoreStaleTimerAndButton() {
        val first = begin()
        assertNull(closes.begin(key, "Renamed", target, 1))
        assertTrue(closes.undo(first))
        val second = begin()
        assertFalse(closes.undo(first))
        assertFalse(closes.finish(first, target, first.due))
        assertEquals(listOf(second), closes.offers.value)
        assertTrue(closes.finish(second, target, second.due))
        assertFalse(closes.finish(second, target, second.due))
    }

    @Test
    fun disconnectAndReopenCancelOnlyTheirOwnChats() {
        val first = begin()
        val second = begin(key.copy(device = "linux"))
        assertTrue(closes.disconnected("mac"))
        assertEquals(listOf(second), closes.offers.value)
        closes.keepOpen(second.key)
        assertFalse(closes.finish(first, target, first.due))
        assertFalse(closes.finish(second, target, second.due))
    }

    @Test
    fun replacedPaneAndSuspendedAppCannotSend() {
        val first = begin()
        assertTrue(runCatching { closes.finish(first, target.copy(epoch = "e2"), first.due) }.isFailure)
        val second = begin()
        assertTrue(runCatching { closes.finish(second, target, second.due + 30_000L) }.isFailure)
        assertTrue(closes.offers.value.isEmpty())
    }
}
