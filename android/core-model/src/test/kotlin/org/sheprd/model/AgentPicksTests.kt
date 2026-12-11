package org.sheprd.model

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

/** Agent picks reach the computer in the order made, and failures clear only their own pick. */
class AgentPicksTests {
    private val key = PaneKey("mac", "p1")
    private val working = Transcript(
        agent = "Claude",
        status = TranscriptStatus.Working,
        turn = Turn(7),
        harnesses = Harnesses(available = listOf("claude", "codex"), current = "claude"),
    )

    @Test
    fun picksAreSentInOrderAndACancelClearsTheNextAgent() = runBlocking {
        val sent = mutableListOf<ChatCommand>()
        val first = CompletableDeferred<Unit>()
        val picks = AgentPicks(this) { _, command ->
            // The first pick is slow; the cancel behind it must still wait.
            if (sent.isEmpty()) {
                sent += command
                first.await()
            } else {
                sent += command
            }
            null
        }
        val done = CompletableDeferred<Unit>()
        picks.pick(key, "codex", working)
        assertEquals("codex", picks.next.value[key]?.agent)
        picks.pick(key, "claude", working) { done.complete(Unit) }
        assertNull(picks.next.value[key])
        first.complete(Unit)
        withTimeout(5_000) { done.await() }
        assertEquals(listOf(ChatCommand.SwitchAgentWhenIdle("codex"), ChatCommand.SwitchAgentWhenIdle("claude")), sent)
        coroutineContext.cancelChildren()
    }

    @Test
    fun anOlderFailureKeepsTheNewerPick() = runBlocking {
        val done = CompletableDeferred<Unit>()
        var calls = 0
        val picks = AgentPicks(this) { _, _ -> if (calls++ == 0) "unreachable" else null }
        picks.pick(key, "codex", working)
        picks.pick(key, "codex", working) { done.complete(Unit) }
        withTimeout(5_000) { done.await() }
        assertEquals("codex", picks.next.value[key]?.agent)
        coroutineContext.cancelChildren()
    }
}
