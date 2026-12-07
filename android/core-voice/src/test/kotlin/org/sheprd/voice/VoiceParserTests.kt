package org.sheprd.voice

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.PaneKey

class VoiceParserTests {
    private val catalog = VoiceCatalog(
        computers = listOf(VoiceCatalog.Host("dev-1", "Studio"), VoiceCatalog.Host("dev-2", "MacBook Air")),
        chats = listOf(
            VoiceCatalog.Chat(PaneKey("dev-1", "c2"), "Ship the widget fix", "Studio", hasQuestion = true),
            VoiceCatalog.Chat(PaneKey("dev-2", "c5"), "Landing page copy", "MacBook Air", hasQuestion = false),
        ),
        repositories = listOf(VoiceCatalog.Repo("dev-1", "forecast", "/Users/demo/forecast")),
    )

    @Test
    fun parsesNeedsMeAllowAndNewWorktreeCommands() {
        val needs = VoiceParser.parse("hey what's waiting on me", catalog)
        assertEquals(VoiceIntent.NEEDS_ME, needs.intent)

        val allow = VoiceParser.parse("allow it", catalog)
        assertEquals(VoiceIntent.ANSWER_CHAT, allow.intent)
        assertEquals(PaneKey("dev-1", "c2"), allow.chat)
        assertEquals(VoiceAnswer.Allow, allow.answer)

        val ws = VoiceParser.parse("new worktree on studio about the login bug and ask cloud to fix it", catalog)
        assertEquals(VoiceIntent.NEW_WORKSPACE, ws.intent)
        assertEquals("dev-1", ws.device)
        assertEquals("claude", ws.agent)
        assertTrue(ws.task?.contains("login bug") == true)
    }

    @Test
    fun newWorktreeWithoutSpokenAgentResolvesRecentAgentInPlan() {
        val withRecent = catalog.copy(recentAgent = "codex")
        val draft = VoiceParser.parse("new worktree on studio about the login bug", withRecent)
        assertEquals(VoiceIntent.NEW_WORKSPACE, draft.intent)
        assertNull(draft.agent)

        val plan = VoiceParser.plan(draft, withRecent)
        assertEquals("codex", plan.draft.agent)
        assertTrue(plan.summary.startsWith("Start Codex"))

        // Without a saved recent agent, plan falls back to Claude.
        val fallback = VoiceParser.plan(draft, catalog)
        assertEquals("claude", fallback.draft.agent)
        assertTrue(fallback.summary.startsWith("Start Claude"))

        // An explicitly spoken agent overrides the saved recent agent.
        val explicit = VoiceParser.parse("new worktree on studio and ask cloud to fix it", withRecent)
        assertEquals("claude", explicit.agent)
        val explicitPlan = VoiceParser.plan(explicit, withRecent)
        assertEquals("claude", explicitPlan.draft.agent)
        assertTrue(explicitPlan.summary.startsWith("Start Claude"))
    }
}
