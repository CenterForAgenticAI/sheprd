package org.sheprd.remote.ui

import kotlinx.coroutines.flow.count
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.DemoData
import org.sheprd.model.Home
import org.sheprd.model.PaneKey
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState

class ReviewAskerTests {
    private val key = PaneKey("mac", "p1")
    private val chat = DetailRoute.Chat(key, "Weather widget")

    @Test
    fun `a chat counts once it leaves the stack, not when covered`() {
        val nav = RootNavigation()
        nav.push(chat)
        val open = nav.entries
        nav.push(DetailRoute.Changes(WorkspaceKey("mac", "w1")))
        assertEquals(emptyList<PaneKey>(), closedChats(open, nav.entries))
        val covered = nav.entries
        nav.showTab(RootTab.HOME)
        assertEquals(listOf(key), closedChats(covered, nav.entries))
    }

    @Test
    fun `the same chat under a new title is still open`() {
        val nav = RootNavigation()
        nav.push(chat)
        val before = nav.entries
        nav.replace(chat.copy(title = "Renamed"))
        assertEquals(emptyList<PaneKey>(), closedChats(before, nav.entries))
    }

    @Test
    fun `only a bare Home is at rest`() {
        val nav = RootNavigation()
        assertTrue(nav.restsOnHome)
        nav.push(chat)
        assertFalse(nav.restsOnHome)
        nav.pop()
        nav.showVoice = true
        assertFalse(nav.restsOnHome)
        nav.showVoice = false
        nav.openAccount()
        assertFalse(nav.restsOnHome)
        nav.closeAccount()
        assertTrue(nav.restsOnHome)
        nav.selectTab(RootTab.SETTINGS)
        assertFalse(nav.restsOnHome)
    }

    private fun fleet(link: MachineLinkState) = FleetUiState(
        machines = DemoData.computers.map { MachineState(it, status = link, home = DemoData.home(it.device)) },
    )

    @Test
    fun `a finished chat counts, and a busy or waiting one does not`() {
        val state = fleet(MachineLinkState.ONLINE)
        for (item in state.chatItems) {
            val finished = item.chat.status in setOf(Home.AgentStatus.DONE, Home.AgentStatus.IDLE) &&
                !item.working && !item.needsYou
            assertEquals(item.chat.title, if (finished) ChatLeft.FINISHED else ChatLeft.OTHER, state.chatLeft(item.key))
        }
        val left = state.chatItems.map { state.chatLeft(it.key) }
        assertTrue(ChatLeft.FINISHED in left)
        assertTrue(ChatLeft.OTHER in left)
        assertEquals(ChatLeft.OTHER, state.chatLeft(PaneKey("gone", "p1")))
    }

    @Test
    fun `a chat whose computer dropped counts as trouble`() {
        val state = fleet(MachineLinkState.OFFLINE)
        assertEquals(ChatLeft.LOST, state.chatLeft(state.chatItems.first().key))
        val connecting = fleet(MachineLinkState.CONNECTING)
        assertEquals(ChatLeft.OTHER, connecting.chatLeft(connecting.chatItems.first().key))
    }

    @Test
    fun `a drop counts even after the computer is back`() = runTest {
        val online = MachineLinkState.ONLINE
        val offline = MachineLinkState.OFFLINE
        val connecting = MachineLinkState.CONNECTING
        assertEquals(1, flowOf(online, connecting, offline, offline, connecting, online).losses().count())
        assertEquals(2, flowOf(online, offline, online, offline).losses().count())
        // Not yet reached since the app came to the front, or only reconnecting.
        assertEquals(0, flowOf(offline, connecting, online).losses().count())
        assertEquals(0, flowOf(online, connecting, online, null).losses().count())
    }
}
