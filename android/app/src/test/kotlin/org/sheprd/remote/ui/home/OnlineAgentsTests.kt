package org.sheprd.remote.ui.home

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.ComputerTags
import org.sheprd.model.DemoData
import org.sheprd.model.Home
import org.sheprd.model.nested
import org.sheprd.model.unreadPanes
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.data.UserSettings

class OnlineAgentsTests {
    @Test
    fun markAllReadFollowsTheFilteredChatsAndTerminalAgents() {
        val studio = DemoData.studio.copy(tags = listOf("Work"))
        val laptop = DemoData.laptop.copy(tags = listOf("home"))
        val home = requireNotNull(DemoData.home(studio.device))
        val terminal = Home.TerminalRow(
            tab = "agent", label = "Agent", panes = listOf(Home.TerminalRow.Pane("p")),
            agent = Home.TerminalRow.DetectedAgent(pane = "p", unread = true),
        )
        val workspace = home.workspaces.first().copy(
            chats = listOf(Home.ChatRow("c", "tab", "Unread", unread = true), Home.ChatRow("r", "read", "Read")),
            terminals = listOf(terminal, terminal.copy(
                tab = "unknown", agent = terminal.agent?.copy(pane = null),
                panes = listOf(Home.TerminalRow.Pane("shell")),
            )),
        )
        val shared = home.copy(workspaces = listOf(workspace))
        val fleet = FleetUiState(machines = listOf(studio, laptop).map { MachineState(it, home = shared) })
        fun targets(tag: String) = unreadPanes(
            fleet.chatItems.filter { ComputerTags.matches(it.computer.tags, tag) }.nested(),
            fleet.agentTerminals.filter { ComputerTags.matches(it.computer.tags, tag) },
        )
        assertEquals(mapOf(laptop.device to listOf("c", "p")), targets("home"))
        assertEquals(mapOf(studio.device to listOf("c", "p")), targets("work"))
    }

    @Test
    fun cachedChatsAndTerminalAgentsFollowTheirComputerLink() {
        val studio = DemoData.computers.first()
        val laptop = DemoData.computers.last()
        val home = requireNotNull(DemoData.home(studio.device))
        val workspace = home.workspaces.first()
        val terminal = Home.TerminalRow(
            tab = "agent",
            label = "claude",
            panes = listOf(Home.TerminalRow.Pane("p")),
            agent = Home.TerminalRow.DetectedAgent(pane = "p", title = "Review", transcript = true),
        )
        val cached = home.copy(workspaces = listOf(workspace.copy(terminals = listOf(terminal))))
        val offline = MachineState(studio, MachineLinkState.OFFLINE, home = cached)
        val online = MachineState(laptop, MachineLinkState.ONLINE, home = DemoData.home(laptop.device))
        val fleet = FleetUiState(machines = listOf(offline, online))
        val all = fleet.agentListing(UserSettings().onlineOnly)
        assertTrue(all.chatItems.any { it.computer == studio })
        assertEquals(1, all.agentTerminals.size)
        assertEquals(setOf(studio.device), all.offlineDevices())

        val shown = fleet.agentListing(true)
        assertFalse(shown.chatItems.isEmpty())
        assertTrue(shown.chatItems.all { it.computer == laptop })
        assertTrue(shown.agentTerminals.isEmpty())

        val connecting = fleet.copy(machines = listOf(offline.copy(status = MachineLinkState.CONNECTING)))
        assertTrue(connecting.offlineDevices().isEmpty())
        assertTrue(connecting.agentListing(true).chatItems.isEmpty())
        val recovered = fleet.copy(machines = listOf(offline.copy(status = MachineLinkState.ONLINE), online))
        assertTrue(recovered.offlineDevices().isEmpty())
        assertEquals(all.chatItems, recovered.agentListing(true).chatItems)
        assertEquals(all.agentTerminals, recovered.agentListing(true).agentTerminals)
    }
}
