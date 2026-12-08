package org.sheprd.remote.ui.workspaces

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.sheprd.model.AgentChoice

class WorkspaceLauncherTests {
    private val agents = listOf("agy", "claude", "codex", "pi").map { AgentChoice(id = it, name = it) }

    @Test
    fun offersTheRecentAgentBesideTheTerminal() {
        val choice = LauncherAgents.of(agents, "codex")
        assertEquals("codex", choice.recent?.id)
        assertEquals(listOf("agy", "claude", "pi"), choice.others.map { it.id })
    }

    @Test
    fun fallsBackToTheFirstAgentWhenNoneOrAnUnknownOneWasStarted() {
        assertEquals("agy", LauncherAgents.of(agents, "").recent?.id)
        assertEquals("agy", LauncherAgents.of(agents, "gone").recent?.id)
        assertEquals(listOf("claude", "codex", "pi"), LauncherAgents.of(agents, null).others.map { it.id })
    }

    @Test
    fun showsOnlyTheTerminalWithoutAgents() {
        val choice = LauncherAgents.of(emptyList(), "claude")
        assertNull(choice.recent)
        assertEquals(emptyList<AgentChoice>(), choice.others)
    }
}
