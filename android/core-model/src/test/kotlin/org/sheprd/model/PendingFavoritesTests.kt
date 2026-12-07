package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PendingFavoritesTests {
    @Test
    fun togglesOptimisticallyAndSettlesWithHome() {
        var pending = PendingFavorites<String>()
        assertFalse(pending.favorite("d1/p1", server = false))

        val (started, token) = pending.begin("d1/p1", favorite = true)
        pending = started
        assertTrue(pending.favorite("d1/p1", server = false))
        assertTrue(pending.favorite("d1/p1", server = true))

        // A stale home still carrying false does not revert the optimistic star.
        pending = pending.settle(scope = { it.startsWith("d1/") }, serverState = { false })
        assertTrue(pending.favorite("d1/p1", server = false))

        pending = pending.confirm("d1/p1", token, matchesServer = false)
        assertTrue(pending.favorite("d1/p1", server = false))

        // Once home reflects true, the override settles and future server updates show through.
        pending = pending.settle(scope = { it.startsWith("d1/") }, serverState = { true })
        assertFalse(pending.favorite("d1/p1", server = false))
    }

    @Test
    fun failureRevertsOnlyMatchingToken() {
        var pending = PendingFavorites<String>()
        val (p1, first) = pending.begin("d1/p1", favorite = true)
        val (p2, second) = p1.begin("d1/p1", favorite = false)
        pending = p2

        // Late failure from the first tap must not clobber the second tap.
        pending = pending.fail("d1/p1", first)
        assertFalse(pending.favorite("d1/p1", server = true))

        pending = pending.fail("d1/p1", second)
        assertTrue(pending.favorite("d1/p1", server = true))
    }

    @Test
    fun settleDropsMissingPaneAndForgetDropsDevice() {
        var pending = PendingFavorites<String>()
        pending = pending.begin("d1/p1", favorite = true).first
        pending = pending.begin("d2/p2", favorite = true).first

        pending = pending.settle(scope = { it.startsWith("d1/") }, serverState = { null })
        assertFalse(pending.favorite("d1/p1", server = false))
        assertTrue(pending.favorite("d2/p2", server = false))

        pending = pending.forget { it.startsWith("d2/") }
        assertFalse(pending.favorite("d2/p2", server = false))
    }

    @Test
    fun homeFavoriteHelpersUpdateChatAndTerminalAgent() {
        val home = requireNotNull(DemoData.home(DemoData.computers.first().device))
        assertEquals(true, home.favoriteState("c1"))
        assertEquals(false, home.favoriteState("c2"))
        assertNull(home.favoriteState("missing"))

        val toggled = home.withFavorite("c1", favorite = false).withFavorite("c2", favorite = true)
        assertEquals(false, toggled.favoriteState("c1"))
        assertEquals(true, toggled.favoriteState("c2"))
    }

    @Test
    fun agentPreferencePicksCurrentThenRecentThenFallback() {
        val options = NewOptions(
            agents = listOf(
                AgentChoice(id = "antigravity", name = "Antigravity"),
                AgentChoice(id = "claude", name = "Claude"),
                AgentChoice(id = "codex", name = "Codex"),
            ),
        )
        assertEquals("codex", options.agent(listOf("", "codex", "claude"))?.id)
        assertEquals("claude", options.agent(listOf("", "opencode", "claude"))?.id)
        assertEquals("claude", options.agent(listOf("", null, "claude"))?.id)
        assertEquals("antigravity", options.agent(listOf("antigravity", "codex", "claude"))?.id)
        assertEquals("codex", options.agent(listOf("opencode", "codex", "claude"))?.id)
        assertNull(NewOptions().agent(listOf("", "codex", "claude")))
    }
}
