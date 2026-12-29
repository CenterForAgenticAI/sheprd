package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class RailPicksTests {
    private val chat = PaneKey("mac", "p1")
    private fun rail(vararg ids: String) = ChatRail(ids.map { RailPanel(it, it) })

    @Test
    fun `a pick holds until it matches what the agent says`() {
        val ticked = RailPicks().set("a", on = true, default = false).choose("mode", "Failed", "All")
        assertTrue(ticked.isOn("a", default = false))
        assertEquals("Failed", ticked.choice("mode", "All"))
        assertEquals(RailPicks(), ticked.set("a", on = false, default = false).choose("mode", "All", "All"))
    }

    @Test
    fun `picks go with their panel and their computer`() {
        val book = RailPickBook()
            .with(chat, "chat-a") { it.set("x", on = true, default = false) }
            .with(chat, "chat-b") { it.set("x", on = true, default = false) }
        val kept = book.keeping(chat, rail("a"))
        assertEquals(setOf("chat-a"), kept.of(chat).keys)
        assertTrue(kept.of(chat).getValue("chat-a").isOn("x", default = false))
        assertTrue(book.of(PaneKey("mac", "p2")).isEmpty())
        assertFalse(book.forgetting("other").of(chat).isEmpty())
        assertEquals(RailPickBook(), book.forgetting("mac"))
        assertEquals(RailPickBook(), book.keeping(chat, ChatRail()))
    }
}
