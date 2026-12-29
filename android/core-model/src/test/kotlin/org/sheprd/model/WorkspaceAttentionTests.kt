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
}
