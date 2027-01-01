package org.sheprd.model

import java.io.File
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** How a time limit counts down, and what a phone sends to set one. */
class TimeLimitTests {
    @Test
    fun `counts a started second and never goes below zero`() {
        assertEquals(60, TimeLimit(1_060_000).left(1_000_000))
        assertEquals(1, TimeLimit(1_000_001).left(1_000_000))
        assertEquals(0, TimeLimit(900_000).left(1_000_000))
        assertEquals(listOf("0:00", "0:48", "41:59", "1:00:00", "10:01:01"), listOf(0L, 48, 2519, 3600, 36_061).map(TimeLimit::clock))
        assertEquals(listOf("15 min", "30 min", "1 hour", "2 hours", "4 hours", "8 hours"), TimeLimit.CHOICES.map(TimeLimit::name))
        assertEquals(listOf("0 seconds", "1 minute 1 second", "2 hours 5 seconds"), listOf(0L, 61, 7205).map(TimeLimit::spoken))
    }

    @Test
    fun `adding time counts from the end, not from this phone's clock`() {
        assertEquals(TimeLimit(1_960_000), TimeLimit(1_060_000).extended())
        assertEquals(
            """{"command":"extend_time_limit","seconds":900}""",
            ChatCommand.ExtendTimeLimit(TimeLimit.STEP).toJsonObject().toString(),
        )
    }

    @Test
    fun `asks as the person, and leaves the time out to turn it off`() {
        assertEquals("""{"command":"set_time_limit","seconds":3600,"loosen":true}""", ChatCommand.SetTimeLimit(3600).toJsonObject().toString())
        assertEquals("""{"command":"set_time_limit","loosen":true}""", ChatCommand.SetTimeLimit(null).toJsonObject().toString())
    }

    @Test
    fun `only a chat that keeps limits offers one`() {
        val chat = Transcript(agent = "Claude")
        assertFalse(chat.offersTimeLimit)
        val listed = chat.copy(commands = listOf(SlashCommand("timer")))
        assertTrue(listed.offersTimeLimit)
        assertFalse(listed.copy(readOnly = true).offersTimeLimit)
    }

    @Test
    fun `the line names what the running turn does`() {
        fun tool(id: Long, status: ToolStatus) = Entry(id, EntryKind.ToolEntry("$id", status = status, title = "Tool $id"))
        val before = tool(1, ToolStatus.IN_PROGRESS)
        val prompt = Entry(2, EntryKind.User("Go on"))
        val chat = Transcript(agent = "Claude", entries = listOf(before, prompt))
        assertNull(chat.runningTool)
        val queued = chat.copy(entries = chat.entries + tool(3, ToolStatus.PENDING))
        assertEquals("Tool 3", queued.runningTool?.title)
        assertEquals("Tool 4", queued.copy(entries = queued.entries + tool(4, ToolStatus.IN_PROGRESS) + tool(5, ToolStatus.PENDING)).runningTool?.title)
    }

    @Test
    fun `a chat is followed with its limit, as the computer reads it`() {
        val fixture = File("../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/subscribe_chat.json")
        val expected = SheprdJson.parseToJsonElement(fixture.readText()).jsonObject
        assertEquals(expected.getValue("time_limits"), LiveRequest.Subscribe(LiveView.Chat("p1")).toJsonObject()["time_limits"])
    }
}
