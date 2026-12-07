package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PendingFavoritesTests {
    @Test
    fun togglesOptimisticallyAndSettlesOnlyAfterConfirmation() {
        var pending = PendingFavorites<String>()
        assertFalse(pending.favorite("d1/p1", server = false))

        val began = pending.begin("d1/p1", favorite = true)
        pending = began.state
        assertTrue(began.shouldStart)
        val taken = pending.takeNext("d1/p1")
        pending = taken.state
        assertEquals(PendingFavorites.Request(favorite = true, token = began.token), taken.request)
        assertTrue(pending.favorite("d1/p1", server = false))

        // While the write is in flight, a non-matching home does not clear it.
        pending = pending.settle(scope = { it.startsWith("d1/") }, serverState = { false })
        assertTrue(pending.favorite("d1/p1", server = false))

        // Confirming before home catches up keeps the override until home reports true.
        val completed = pending.complete("d1/p1", began.token, matchesServer = false)
        assertFalse(completed.keepGoing)
        pending = completed.state
        pending = pending.settle(scope = { it.startsWith("d1/") }, serverState = { false })
        assertTrue(pending.favorite("d1/p1", server = false))

        pending = pending.settle(scope = { it.startsWith("d1/") }, serverState = { true })
        assertFalse(pending.favorite("d1/p1", server = false))
    }

    @Test
    fun quickReversalCoalescesAndStaysProtectedAcrossDelayedHomes() {
        var pending = PendingFavorites<String>()
        val first = pending.begin("d1/p1", favorite = true)
        assertTrue(first.shouldStart)
        val takeFirst = first.state.takeNext("d1/p1")
        assertEquals(PendingFavorites.Request(favorite = true, token = first.token), takeFirst.request)
        pending = takeFirst.state

        // Reverse while the first write is still pending: reuses the active loop.
        val second = pending.begin("d1/p1", favorite = false)
        assertFalse(second.shouldStart)
        pending = second.state
        assertFalse(pending.favorite("d1/p1", server = true))

        // A delayed unstarred home must not clear the second tap before its request starts.
        pending = pending.settle(scope = { it.startsWith("d1/") }, serverState = { false })
        assertFalse(pending.favorite("d1/p1", server = true))

        // First request finishes -> loop claims and sends the second tap.
        val afterFirst = pending.complete("d1/p1", first.token, matchesServer = false)
        assertTrue(afterFirst.keepGoing)
        val takeSecond = afterFirst.state.takeNext("d1/p1")
        assertEquals(PendingFavorites.Request(favorite = false, token = second.token), takeSecond.request)
        pending = takeSecond.state

        // Even if the first request's starred home arrives now, UI stays unstarred.
        pending = pending.settle(scope = { it.startsWith("d1/") }, serverState = { true })
        assertFalse(pending.favorite("d1/p1", server = true))

        // Second request finishes before its matching home arrives: stays protected across starred home.
        val afterSecond = pending.complete("d1/p1", second.token, matchesServer = true)
        assertFalse(afterSecond.keepGoing)
        pending = afterSecond.state
        pending = pending.settle(scope = { it.startsWith("d1/") }, serverState = { true })
        assertFalse(pending.favorite("d1/p1", server = true))

        // Once home settles on false, the override clears.
        pending = pending.settle(scope = { it.startsWith("d1/") }, serverState = { false })
        assertTrue(pending.favorite("d1/p1", server = true))
    }

    @Test
    fun coalescedWriteDropsAtOnceWhenMatchingHomeArrivedBeforeReply() {
        var pending = PendingFavorites<String>()
        val first = pending.begin("d1/p1", favorite = true)
        pending = first.state.takeNext("d1/p1").state
        val second = pending.begin("d1/p1", favorite = false)
        pending = second.state

        pending = pending.complete("d1/p1", first.token, matchesServer = false).state
        pending = pending.takeNext("d1/p1").state

        // The second write's matching home arrives before its HTTP reply returns.
        pending = pending.settle(scope = { it.startsWith("d1/") }, serverState = { false })
        val afterSecond = pending.complete("d1/p1", second.token, matchesServer = true)
        assertFalse(afterSecond.keepGoing)
        pending = afterSecond.state

        // Override is cleared at once so a later change from another device is not hidden.
        assertTrue(pending.favorite("d1/p1", server = true))
    }

    @Test
    fun failureRevertsOnlyLatestToken() {
        var pending = PendingFavorites<String>()
        val first = pending.begin("d1/p1", favorite = true)
        val second = first.state.begin("d1/p1", favorite = false)
        pending = second.state

        // Late failure from the superseded tap keeps the loop going for the newer tap.
        val failedFirst = pending.fail("d1/p1", first.token)
        assertTrue(failedFirst.keepGoing)
        pending = failedFirst.state
        assertFalse(pending.favorite("d1/p1", server = true))

        val failedSecond = pending.fail("d1/p1", second.token)
        assertFalse(failedSecond.keepGoing)
        pending = failedSecond.state
        assertTrue(pending.favorite("d1/p1", server = true))
    }

    @Test
    fun settleDropsMissingPaneAndForgetDropsDevice() {
        var pending = PendingFavorites<String>()
        pending = pending.begin("d1/p1", favorite = true).state
        pending = pending.begin("d2/p2", favorite = true).state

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
