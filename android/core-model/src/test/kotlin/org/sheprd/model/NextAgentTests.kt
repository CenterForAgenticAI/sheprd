package org.sheprd.model

import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Test
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue

/** Picking another agent while one answers switches for the next prompt. */
class NextAgentTests {
    private val both = Harnesses(available = listOf("claude", "codex"), current = "claude")
    private val working = Transcript(agent = "Claude", status = TranscriptStatus.Working, turn = Turn(7), harnesses = both)

    @Test
    fun aScheduledSwitchEncodesWhenIdle() {
        val json = ChatCommand.SwitchAgentWhenIdle("codex").toJsonObject()
        assertEquals("switch_agent", json["command"]?.jsonPrimitive?.content)
        assertEquals("codex", json["agent"]?.jsonPrimitive?.content)
        assertTrue(json["when_idle"]!!.jsonPrimitive.boolean)
    }

    @Test
    fun theNextAgentWaitsForTheTurnItWasPickedIn() {
        assertNull(NextAgent.picking("codex", working.copy(status = TranscriptStatus.Idle, turn = null)))
        val next = NextAgent.picking("codex", working)!!
        assertEquals("codex", next.waiting(working))
        assertNull(next.waiting(working.copy(status = TranscriptStatus.Idle, turn = null)))
        assertNull(next.waiting(working.copy(harnesses = both.copy(current = "codex"))))
        assertNull(next.waiting(working.copy(turn = Turn(9))))
    }
}
