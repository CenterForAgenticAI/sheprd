package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AgentNestingTests {
    private val now = 1_800_000_000_000L
    private val workspace = Home.Workspace(id = "w", label = "Forecast", cwd = "/forecast")

    private fun chat(pane: String, creator: String? = null, managed: Boolean = creator != null, status: Home.AgentStatus = Home.AgentStatus.IDLE) =
        Home.ChatRow(
            pane = pane, tab = pane, title = pane, status = status,
            labelTarget = "target-$pane", creator = creator?.let { "target-$it" }, managed = managed,
        )

    private fun items(vararg chats: Home.ChatRow) = chats.map { ChatItem(DemoData.studio, workspace, it) }

    @Test
    fun activityListsDirectWorkersEvenWhenHomeListsThemSeparately() {
        val parent = chat("lead")
        val worker = chat("worker", "lead", managed = false, status = Home.AgentStatus.WORKING).copy(favorite = true)
        val legacy = chat("legacy").copy(coordinator = parent.labelTarget)
        val nested = chat("nested", "worker").copy(coordinator = parent.labelTarget)
        val asking = chat("question", "lead", status = Home.AgentStatus.BLOCKED)
        val home = Home(
            computer = "host", fingerprint = "", connected = true, waiting = 0,
            workspaces = listOf(
                workspace.copy(chats = listOf(parent, legacy, nested)),
                workspace.copy(id = "other", chats = listOf(worker, asking, chat("unrelated"))),
            ),
        )
        assertEquals(listOf(asking, worker, legacy), home.workersOf(parent))
        assertEquals(listOf(worker), home.workersOf(parent).filter { it.workerRunning })
        assertEquals(listOf(nested), home.workersOf(worker))
        assertTrue(home.workersOf(parent.copy(labelTarget = null)).isEmpty())
    }

    @Test
    fun workersListUnderTheChatThatBeganItAll() {
        val rows = listOf(chat("review", "lead"), chat("lead"), chat("helper", "review"))
        assertEquals(mapOf("review" to "lead", "helper" to "lead"), AgentNesting.callers(rows))
    }

    @Test
    fun aChatThePersonPromptedOrWhoseCallerIsGoneKeepsItsRow() {
        assertTrue(AgentNesting.callers(listOf(chat("lead"), chat("mine", "lead", managed = false))).isEmpty())
        assertTrue(AgentNesting.callers(listOf(chat("orphan", "closed"))).isEmpty())
    }

    @Test
    fun aStarredWorkerKeepsItsRowAndItsOwnWorkers() {
        val starred = chat("review", "lead").copy(favorite = true)
        assertEquals(mapOf("helper" to "review"), AgentNesting.callers(listOf(chat("lead"), starred, chat("helper", "review"))))
    }

    @Test
    fun chatsNamingEachOtherAllShow() {
        assertTrue(AgentNesting.callers(listOf(chat("a", "b"), chat("b", "a"))).isEmpty())
    }

    @Test
    fun aCallerWaitsOnWhatWorksAndIsLiftedByWhatNeedsThePerson() {
        val waiting = items(chat("lead"), chat("done", "lead"), chat("busy", "lead", status = Home.AgentStatus.WORKING)).nested().single()
        assertEquals(listOf("busy", "done"), waiting.workers.map { it.chat.pane })
        assertEquals(1, waiting.waitsOn)
        assertTrue(HomeRow.Chat(waiting).working)
        val asked = items(chat("lead"), chat("w", "lead", status = Home.AgentStatus.BLOCKED)).nested().single()
        assertTrue(HomeRow.Chat(asked).needsYou)
        assertFalse(asked.needsYou)
    }

    @Test
    fun anUnreadCallerWaitsAndAWorkersShellCounts() {
        val shell = chat("w", "lead").copy(summary = Home.Summary(connected = true, status = TranscriptStatus.Idle, running = 1))
        assertEquals(ChatRowState.BACKGROUND, ChatRowStatus.worker(shell.copy(unread = true), now).state)
        val lead = items(chat("lead").copy(unread = true), shell).nested().single()
        assertEquals(1, lead.waitsOn)
        assertTrue(HomeRow.Chat(lead).working && HomeRow.Chat(lead).unread)
        assertEquals(0, items(shell.copy(pane = "lead", labelTarget = "target-lead", managed = false), shell).nested().single().waitsOn)
    }

    @Test
    fun accountCountsAnUnreadWorkerWhoseCallerIsInAnotherFolder() {
        val inbox = ChatInbox("session", 1, settled = true, limited = false, scheduled = false, changed = false, attempted = false, expired = false)
        val summary = Home.Summary(connected = true, status = TranscriptStatus.Idle, inbox = inbox)
        val worker = chat("worker", "lead").copy(unread = true)
        fun unread(lead: Home.ChatRow) = unreadPanes(items(lead, worker).nested(), emptyList()).values.flatten()
        assertEquals(listOf("worker"), unreadPanes(items(worker).nested(), emptyList()).values.flatten())
        assertTrue(unread(chat("lead")).isEmpty())
        assertEquals(listOf("worker"), unread(chat("lead").copy(summary = summary)))
        assertEquals(listOf("worker"), unread(chat("lead").copy(summary = summary.copy(inbox = inbox.copy(settled = false, untilMs = now)))))
    }

    @Test
    fun unreadOnlyKeepsAReadCallerWhoseWorkerWaitsOnThePerson() {
        fun lists(status: Home.AgentStatus) =
            items(chat("lead"), chat("w", "lead", status = status).copy(unread = true)).nested().single().listsAsUnread
        assertTrue(lists(Home.AgentStatus.BLOCKED))
        assertFalse(lists(Home.AgentStatus.IDLE))
    }

    @Test
    fun selectingKeepsWorkersInTheirCallersSection() {
        val chats = items(chat("lead"), chat("busy", "lead", status = Home.AgentStatus.WORKING), chat("done", "lead")).nested()
        val section = AgentSort.organize(AgentSort.PRIORITY, chats, emptyList()).single()
        assertEquals("working", section.id)
        assertEquals(listOf("lead", "busy", "done"), section.unnested().items.map { it.paneKey?.pane })
    }

    @Test
    fun aWorkersLineIsShort() {
        fun read(fields: String, status: String = "idle") = ChatRowStatus.worker(
            SheprdJson.decodeFromString(Home.ChatRow.serializer(), """{"pane":"p","tab":"t","title":"T","status":"$status","managed":true$fields}"""), now,
        )
        val ended = ""","summary":{"connected":true,"standing":"idle","status":{"state":"idle"},"last_turn_ended_ms":${now - 60_000L}}"""
        assertEquals(ChatRowStatus(ChatRowState.REPORTED, "Reported 1m ago", tellsTime = true), read(ended))
        assertEquals("Idle", read("").text)
        assertEquals("Needs you", read("", status = "blocked").text)
        assertEquals("Waiting on 1 agent", ChatRowStatus.waiting(1).text)
    }
}
