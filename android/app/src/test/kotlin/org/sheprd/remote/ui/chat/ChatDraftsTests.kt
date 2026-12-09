package org.sheprd.remote.ui.chat

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Test
import org.sheprd.model.PaneKey

class ChatDraftsTests {
    @Test
    fun `a pane's draft outlives the screen that typed it`() {
        val key = PaneKey("mac", "draft-kept")
        ChatDrafts.of(key).text = "half a message"
        assertEquals("half a message", ChatDrafts.of(key).text)
        ChatDrafts.of(key).clear()
    }

    @Test
    fun `each pane has its own draft`() {
        val one = PaneKey("mac", "draft-one")
        val two = PaneKey("mac", "draft-two")
        ChatDrafts.of(one).text = "for one"
        assertEquals("", ChatDrafts.of(two).text)
        assertEquals("for one", ChatDrafts.of(one).text)
        ChatDrafts.of(one).clear()
    }

    @Test
    fun `an empty draft is dropped once another pane is opened`() {
        val left = PaneKey("mac", "draft-left")
        val first = ChatDrafts.of(left)
        ChatDrafts.of(PaneKey("mac", "draft-other"))
        assertNotSame(first, ChatDrafts.of(left))
        val kept = ChatDrafts.of(left).apply { text = "keep" }
        ChatDrafts.of(PaneKey("mac", "draft-other"))
        assertSame(kept, ChatDrafts.of(left))
        kept.clear()
    }
}
