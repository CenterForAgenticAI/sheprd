package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatRowStatusTests {
    private val now = 1_800_000_000_000L
    private val minute = 60_000L

    /** Where the chat whose home row has this `summary` JSON stands now. */
    private fun read(summary: String?, status: String = "idle", unread: Boolean = false): ChatRowStatus {
        val fields = if (summary == null) "" else ""","summary":{"connected":true,$summary}"""
        val json = """{"pane":"p1","tab":"t1","title":"Chat","status":"$status","unread":$unread$fields}"""
        return ChatRowStatus.of(SheprdJson.decodeFromString(Home.ChatRow.serializer(), json), now)
    }

    private fun standing(name: String, state: String = name, rest: String = "") =
        """"standing":"$name","status":{"state":"$state"}$rest"""

    @Test
    fun workingCountsFromTheTurnsStart() {
        fun after(ms: Long) = read(standing("working", rest = ""","turn_started_ms":${now - ms}"""), status = "working")
        assertEquals("Working · 12s", after(12_000L).text)
        assertEquals("Working · 4m 12s", after(252_000L).text)
        assertEquals("Working · 1h 4m", after(64 * minute + 5_000L).text)
        assertEquals("Working · 0s", after(-5_000L).text)
        assertTrue(after(252_000L).tellsTime)

        val untimed = read(standing("working"))
        assertEquals(ChatRowStatus(ChatRowState.WORKING, "Working"), untimed)
        assertEquals(Home.AgentStatus.WORKING, untimed.rail)
        assertFalse(untimed.dashedRail)
    }

    @Test
    fun whatNeedsThePersonHasARedRail() {
        val asking = read(standing("asking", "working"), status = "working")
        assertEquals(ChatRowStatus(ChatRowState.ASKING, "Question · needs an answer"), asking)
        val signIn = read(""""standing":"sign_in","status":{"state":"failed","message":"refused","restarts":true}""")
        assertEquals(ChatRowStatus(ChatRowState.SIGN_IN, "Sign in to continue"), signIn)
        val failed = read(standing("failed"))
        listOf(asking, signIn, failed).forEach {
            assertEquals(Home.AgentStatus.BLOCKED, it.rail)
            assertFalse(it.tellsTime)
        }
    }

    @Test
    fun aFailureSaysWhyOnOneLineAndOffersARestartOnlyWhenItCan() {
        fun failed(rest: String) = read(""""standing":"failed","status":{"state":"failed"$rest}""")
        assertEquals(
            ChatRowStatus(ChatRowState.FAILED, "Failed · agent stopped answering", restarts = true),
            failed(""","message":"  agent stopped\n  answering ","restarts":true"""),
        )
        assertFalse(failed(""","message":"crashed"""").restarts)
        assertEquals(ChatRowStatus(ChatRowState.FAILED, "Failed"), failed(""","message":" """"))
        assertEquals("Failed · ".length + 200, failed(""","message":"${"x".repeat(5_000)}"""").text.length)
    }

    @Test
    fun workLeftRunningIsIdleUntilItsReplyIsUnread() {
        val ended = ""","last_turn_ended_ms":${now - 18 * minute}"""
        val one = read(standing("idle", rest = """$ended,"running":1"""), status = "working")
        assertEquals(ChatRowStatus(ChatRowState.BACKGROUND, "Idle · 1 still running"), one)
        assertEquals(Home.AgentStatus.WORKING, one.rail)
        assertTrue(one.dashedRail)
        assertEquals("Idle · 3 still running", read(standing("idle", rest = ""","running":3""")).text)

        val unread = read(standing("idle", rest = """$ended,"running":1"""), status = "working", unread = true)
        assertEquals(ChatRowStatus(ChatRowState.FINISHED, "Finished · 1 still running"), unread)
        assertEquals(Home.AgentStatus.DONE, unread.rail)
        assertFalse(unread.dashedRail)
        assertEquals(unread, read(standing("idle", rest = """$ended,"running":1"""), status = "done"))
    }

    @Test
    fun finishedAndIdleSayWhen() {
        fun ended(ms: Long) = ""","last_turn_ended_ms":${now - ms}"""
        val finished = read(standing("idle", rest = ended(3 * minute)), status = "done", unread = true)
        assertEquals(ChatRowStatus(ChatRowState.FINISHED, "Finished 3m ago", tellsTime = true), finished)
        assertEquals(Home.AgentStatus.DONE, finished.rail)
        assertEquals("Finished just now", read(standing("idle", rest = ended(5_000L)), unread = true).text)
        assertEquals(ChatRowStatus(ChatRowState.FINISHED, "Finished"), read(standing("idle"), unread = true))

        val idle = read(standing("idle", rest = ended(120 * minute)))
        assertEquals(ChatRowStatus(ChatRowState.IDLE, "Idle · 2h ago", tellsTime = true), idle)
        assertNull(idle.rail)
        assertEquals(ChatRowStatus(ChatRowState.IDLE, "Idle"), read(standing("idle")))
        // An agent that exited reads like one that waits.
        assertEquals(idle, read(""""standing":"exited","status":{"state":"exited","message":"bye","restarts":true}${ended(120 * minute)}"""))
    }

    @Test
    fun startingHasNoRail() {
        val starting = read(standing("starting"))
        assertEquals(ChatRowStatus(ChatRowState.STARTING, "Starting…"), starting)
        assertNull(starting.rail)
    }

    @Test
    fun anOlderComputerOrANewStandingFallsBackToStatusAndQuestion() {
        val question = ""","question":{"id":1,"tool":{"id":"x","title":"Run tests?"},"title":"Run tests?","options":[]}"""
        listOf("", """"standing":"dreaming",""", """"standing":null,""").forEach { told ->
            fun state(state: String, rest: String = "", status: String = "idle") =
                read("""$told"status":{"state":"$state"$rest}""", status).state
            assertEquals(ChatRowState.WORKING, state("working"))
            assertEquals(ChatRowState.STARTING, state("starting"))
            assertEquals(ChatRowState.IDLE, state("idle"))
            assertEquals(ChatRowState.IDLE, state("exited", ""","message":"bye""""))
            assertEquals(ChatRowState.WORKING, state("idle", status = "working"))
            assertEquals(ChatRowState.FINISHED, state("idle", status = "done"))
            assertEquals(
                ChatRowStatus(ChatRowState.FAILED, "Failed · crashed"),
                read("""$told"status":{"state":"failed","message":"crashed"}""", status = "blocked"),
            )
            assertEquals(
                ChatRowStatus(ChatRowState.ASKING, "Question · needs an answer"),
                read("""$told"status":{"state":"working"}$question"""),
            )
            assertEquals(
                ChatRowState.BACKGROUND,
                read("""$told"status":{"state":"idle"},"running":2""", status = "working").state,
            )
            assertEquals(ChatRowStatus(ChatRowState.ASKING, "Needs you"), read("""$told"status":{"state":"idle"}""", status = "blocked"))
        }
    }

    @Test
    fun aChatNotLinkedYetReadsItsPanesStatus() {
        assertEquals(ChatRowState.WORKING, read(null, status = "working").state)
        assertEquals(ChatRowState.IDLE, read(null, status = "idle").state)
        assertEquals(ChatRowState.FINISHED, read(null, status = "done").state)
        assertEquals(ChatRowState.STARTING, read(null, status = "unknown").state)
        assertEquals("Needs you", read(null, status = "blocked").text)
        // Linked, but its transcript has not arrived.
        val blank = Home.ChatRow(pane = "p", tab = "t", title = "", status = Home.AgentStatus.IDLE, summary = Home.Summary(standing = Home.Standing.STARTING))
        assertEquals(ChatRowState.IDLE, ChatRowStatus.of(blank, now).state)
    }

    @Test
    fun restartIsSentLikeTheOtherCommands() {
        assertEquals("""{"command":"restart"}""", ChatCommand.Restart.toJsonObject().toString())
    }
}
