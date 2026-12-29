package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Test

class WorkspaceAttentionTests {
    @Test fun requestsTakePriorityAndRepliesRespectComputerAndInboxFilters() {
        val workspace = Home.Workspace(id = "w", label = "app", cwd = "/app")
        val deferred = ChatInbox("s", 1, true, false, false, false, false, false)
        val asking = ChatItem(DemoData.studio, workspace, Home.ChatRow(
            pane = "p", tab = "t", title = "Tests", status = Home.AgentStatus.BLOCKED,
            unread = true, summary = Home.Summary(inbox = deferred),
        ))
        val settled = asking.copy(chat = asking.chat.copy(pane = "q", status = Home.AgentStatus.DONE))
        val reply = settled.copy(chat = settled.chat.copy(pane = "r", summary = null))
        val read = reply.copy(chat = reply.chat.copy(pane = "read", unread = false, labelTarget = "parent"))
        val worker = reply.copy(chat = reply.chat.copy(pane = "worker", managed = true, creator = "parent"))
        val waiting = worker.copy(chat = worker.chat.copy(pane = "waiting", status = Home.AgentStatus.BLOCKED))
        val terminal = TerminalItem(DemoData.laptop, workspace, Home.TerminalRow(
            tab = "t", label = "Terminal", panes = listOf(Home.TerminalRow.Pane("a")),
            agent = Home.TerminalRow.DetectedAgent(unread = true),
        ))
        val chats = listOf(asking, settled, reply, read, worker, waiting)
        val single = WorkspaceAttention(setOf(DemoData.studio.device), chats, listOf(terminal))
        assertEquals(listOf(HomeRow.Chat(asking), HomeRow.Chat(waiting)), single.requests)
        assertEquals(listOf(HomeRow.Chat(reply)), single.replies)
        val all = WorkspaceAttention(setOf(DemoData.studio.device, DemoData.laptop.device), chats, listOf(terminal))
        assertEquals(single.replies + HomeRow.AgentTerminal(terminal), all.replies)
    }

    @Test fun splitPanesOpenTheirOwnAgentsEvenWithABusyPrimary() {
        val workspace = Home.Workspace(id = "w", label = "app", cwd = "/app")
        val device = DemoData.studio
        val busy = Home.TerminalRow.DetectedAgent(pane = "a", status = Home.AgentStatus.WORKING)
        val blocked = busy.copy(pane = "b", status = Home.AgentStatus.BLOCKED, unread = true)
        val reply = busy.copy(pane = "c", status = Home.AgentStatus.DONE, unread = true, transcript = true)
        val tab = Home.TerminalRow(
            tab = "t", label = "Shell", agent = busy, panes = listOf(
                Home.TerminalRow.Pane("a", focused = true),
                Home.TerminalRow.Pane("b", agent = blocked),
                Home.TerminalRow.Pane("c", agent = reply),
            ),
        )
        fun attention(primary: Home.TerminalRow.DetectedAgent) = WorkspaceAttention(
            setOf(device.device), emptyList(), listOf(TerminalItem(device, workspace, tab.copy(agent = primary))),
        )
        // Chat metadata is resolved from the original tab after navigation.
        val key = PaneKey(device.device, "c")
        val pending = PendingFavorites<PaneKey>().begin(key, true).state
        val item = TerminalItem(device, workspace, tab)
        val selected = requireNotNull(item.forAgent(key, pending))
        assertEquals("c", selected.paneId)
        assertEquals(true, selected.opensAsChat)
        assertEquals(true, selected.favorite)
        assertEquals(false, item.favorite)
        assertEquals(null, item.forAgent(key.copy(device = "another"), pending))
        assertEquals(null, item.forAgent(key.copy(pane = "gone"), pending))
        val home = Home(computer = "test", fingerprint = "test", connected = true, waiting = 2,
            workspaces = listOf(workspace.copy(terminals = listOf(tab))))
        val starred = home.withFavorite("c", true)
        assertEquals(true, starred.favoriteState("c"))
        assertEquals(false, starred.favoriteState("a"))

        val first = attention(busy)
        assertEquals(listOf("b"), first.requests.map { it.paneKey?.pane })
        assertEquals("c", first.replies.single().paneKey?.pane)
        assertEquals(true, (first.replies.single() as HomeRow.AgentTerminal).item.opensAsChat)
        assertEquals(listOf("a", "b"), attention(blocked.copy(pane = "a")).requests.map { it.paneKey?.pane })
    }
}
