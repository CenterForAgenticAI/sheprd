package org.sheprd.remote.ui.chat

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.AgentRoute
import org.sheprd.model.Computer
import org.sheprd.model.Cursor
import org.sheprd.model.FileLink
import org.sheprd.model.Fingerprint
import org.sheprd.model.Home
import org.sheprd.model.PaneKey
import org.sheprd.model.ScreenLink
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.ChatViewState
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.ui.DetailRoute

class ChatLinkOpeningTests {
    private fun machine(device: String, digit: Char, home: Home?) =
        MachineState(Computer(device, device, emptyList(), Fingerprint("$digit".repeat(64))), MachineLinkState.ONLINE, home = home, homeLive = true)

    private fun home(pane: String) = Home(
        computer = "x",
        fingerprint = "x",
        connected = true,
        waiting = 0,
        workspaces = listOf(
            Home.Workspace(
                id = "w1",
                label = "relay",
                cwd = "/r",
                terminals = listOf(
                    Home.TerminalRow(
                        tab = "t1",
                        label = "claude",
                        panes = listOf(Home.TerminalRow.Pane(pane)),
                        agent = Home.TerminalRow.DetectedAgent(pane = pane, title = "Review", transcript = true),
                    ),
                ),
            ),
        ),
    )

    @Test
    fun `copied chat references resolve across hosts by thread and never by a reused pane`() {
        val id = "0123abcd-0123-4567-89ab-0123456789ab"
        val chat = Home.ChatRow("a/b", "t1", "Fix]\n[login", summary = Home.Summary(connected = true, threadId = id, epoch = "epoch"))
        val home = home("a/b")
        val source = machine("studio", 'd', home.copy(workspaces = listOf(home.workspaces.first().copy(chats = listOf(chat)))))
        val text = requireNotNull(ScreenLink.chatReference(chat, source.computer))
        assertEquals("[Sheprd chat](sheprd://chat-thread/a%2Fb?on=dddddddddddddddd&thread=$id)", text)
        val desktop = "sheprd://chat-thread/core:t7?on=ssh:studio&thread=$id"
        val link = ScreenLink.parse(desktop)!!
        val opened = ChatLinkOpening.Opens(AgentRoute.Chat(PaneKey("studio", "a/b"), chat.title, id))
        assertEquals(opened, ChatLinkOpening.of(link, "mac", machines + source))
        val mobile = ScreenLink.parse(text.substringAfter("](").dropLast(1))!!
        assertEquals(opened, ChatLinkOpening.of(mobile, "mac", machines + source))
        val stale = source.copy(homeLive = false)
        assertTrue(ChatLinkOpening.of(link, "mac", machines + stale) is ChatLinkOpening.Refused)
        assertEquals(opened, ChatLinkOpening.of(link, "mac", machines + source + stale))
        assertTrue(ChatLinkOpening.of(link, "mac", machines + source.copy(status = MachineLinkState.OFFLINE)) is ChatLinkOpening.Refused)
        val twin = machine("twin", 'd', null)
        assertTrue(ChatLinkOpening.of(mobile, "mac", machines + source + twin) is ChatLinkOpening.Refused)
        assertTrue(ChatLinkOpening.of(link, "mac", machines) is ChatLinkOpening.Refused)
        assertTrue(ChatLinkOpening.of(link, "mac", machines + source + source) is ChatLinkOpening.Refused)
        val wrong = ScreenLink.parse("sheprd://chat-thread/p?on=bbbbbbbbbbbbbbbb&thread=$id")!!
        assertTrue(ChatLinkOpening.of(wrong, "mac", machines + source) is ChatLinkOpening.Refused)
        assertNull(ScreenLink.parse("$desktop&thread=$id"))
        assertNull(ScreenLink.parse("sheprd://chat/p?on=local&thread=bad"))
    }

    // "t7" is 0x74 0x37.
    @Test
    fun `copy from the list checks the selected host and run again without opening the chat`() {
        val id = "0123abcd-0123-4567-89ab-0123456789ab"
        val summary = Home.Summary(connected = true, threadId = id, epoch = "run")
        val home = home("p")
        fun host(device: String, digit: Char, live: Home.Summary): MachineState {
            val row = Home.ChatRow("p", "t1", "private", summary = live)
            return machine(device, digit, home.copy(workspaces = listOf(home.workspaces.first().copy(chats = listOf(row)))))
        }
        val other = host("mac", 'a', summary.copy(threadId = null))
        val source = host("studio", 'd', summary)
        val selected = FleetUiState(listOf(source)).chatItems.single()
        fun copy(current: MachineState) = FleetUiState(listOf(other, current)).chatReference(selected)
        assertEquals("[Sheprd chat](sheprd://chat-thread/p?on=dddddddddddddddd&thread=$id)", copy(source))
        assertNull(copy(source.copy(homeLive = false)))
        assertNull(copy(source.copy(status = MachineLinkState.OFFLINE)))
        assertNull(copy(host("studio", 'd', summary.copy(epoch = "reused"))))
        assertNull(copy(host("studio", 'd', summary.copy(threadId = null))))
        assertNull(copy(host("studio", 'd', summary.copy(connected = false))))
        assertNull(copy(host("studio", 'c', summary)))

        val fleet = FleetUiState(listOf(other, source))
        val session = ChatViewState(selected.key, connected = true, stale = false, cursor = Cursor("run", 1))
        assertEquals(copy(source), fleet.sessionReference(selected, session, id))
        assertNull(fleet.sessionReference(selected, session.copy(stale = true), id))
        assertNull(fleet.sessionReference(selected, session.copy(cursor = Cursor("other", 1)), id))
        assertNull(fleet.sessionReference(selected, session, "wrong-thread"))
    }

    private val machines = listOf(
        machine("mac", 'a', home("core:0a1b2c3d-7437")),
        machine("linux", 'b', home("p2")),
        machine("new", 'c', null),
    )

    private fun tap(url: String) = ChatLinkOpening.of(ScreenLink.parse(url)!!, "mac", machines)

    @Test
    fun `a pane named as its agent names it opens as the phone lists it`() {
        val key = PaneKey("mac", "core:0a1b2c3d-7437")
        assertEquals(ChatLinkOpening.Opens(AgentRoute.Chat(key, "Review")), tap("sheprd://chat/core:t7"))
        assertEquals(ChatLinkOpening.Opens(AgentRoute.Term(key, "claude")), tap("sheprd://term/core:t7"))
    }

    @Test
    fun `a link opens on the computer it names`() {
        assertEquals(
            ChatLinkOpening.Opens(AgentRoute.Chat(PaneKey("linux", "p2"), "Review")),
            tap("sheprd://chat/p2?on=bbbbbbbbbbbbbbbb"),
        )
        assertEquals(
            ChatLinkOpening.Opens(AgentRoute.Changes(WorkspaceKey("linux", "w1"))),
            tap("sheprd://changes/w1?on=bbbbbbbbbbbbbbbb"),
        )
    }

    @Test
    fun `a link that leads nowhere says why`() {
        assertEquals(
            ChatLinkOpening.Refused("That is on a computer this phone is not paired with."),
            tap("sheprd://workspace/w1?on=dddddddddddddddd"),
        )
        assertEquals(ChatLinkOpening.Refused("new is not connected yet."), tap("sheprd://workspace/w1?on=cccccccccccccccc"))
        assertEquals(ChatLinkOpening.Refused("That is no longer on mac."), tap("sheprd://chat/p2"))
    }

    @Test
    fun `a file link in a remote chat opens the remote file route with line range`() {
        val ws = Home.Workspace(
            id = "w1",
            label = "relay",
            branch = "topic",
            cwd = "/Users/penso/repo",
        )
        val mac = machine("mac", 'a', Home(computer = "mac", fingerprint = "x", connected = true, waiting = 0, workspaces = listOf(ws)))
        val offline = machine("off", 'b', null)
        val link = FileLink.parse("file:///Users/penso/repo/crates/app/home.rs#L234-L305")!!

        assertEquals(
            ChatFileOpening.Opens(
                DetailRoute.Files(
                    key = WorkspaceKey("mac", "w1"),
                    branch = "topic",
                    checkout = "",
                    path = "crates/app/home.rs",
                    line = 234,
                    endLine = 305,
                    absolutePath = "/Users/penso/repo/crates/app/home.rs",
                ),
            ),
            ChatFileOpening.of(link, "mac", ws, listOf(mac, offline)),
        )
        assertEquals(
            ChatFileOpening.Refused("off is not connected yet."),
            ChatFileOpening.of(link, "off", null, listOf(mac, offline)),
        )
        assertEquals(
            ChatFileOpening.Refused("That file is outside mac’s open workspaces."),
            ChatFileOpening.of(FileLink.parse("file:///etc/hosts")!!, "mac", ws, listOf(mac, offline)),
        )
    }
}
