package org.sheprd.model

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/**
 * The agent picks sent to each chat, one after another in the order they were made: a cancel
 * that overtook the pick it cancels would let that pick schedule its switch again. Keeps each
 * chat's next agent while its screen is gone, as the computer keeps the scheduled switch.
 */
class AgentPicks(
    private val scope: CoroutineScope,
    private val send: suspend (PaneKey, ChatCommand) -> String?,
) {
    private class Pick(val number: Long, val command: ChatCommand, val done: (String?) -> Unit)

    private val _next = MutableStateFlow<Map<PaneKey, NextAgent>>(emptyMap())

    /** The agent each chat switches to once its running turn ends. */
    val next: StateFlow<Map<PaneKey, NextAgent>> = _next.asStateFlow()

    private val queues = mutableMapOf<PaneKey, Channel<Pick>>()
    private val latest = mutableMapOf<PaneKey, Long>()
    private var count = 0L

    /**
     * Picks [agent] for [key]'s chat: at once while it is idle, else once its turn ends, when
     * it shows as the next agent. Queued now, so picks reach the computer in the order made; a
     * failure clears the next agent only while it is still the newest pick.
     */
    fun pick(key: PaneKey, agent: String, transcript: Transcript, done: (String?) -> Unit = {}) {
        val command = if (transcript.answering) ChatCommand.SwitchAgentWhenIdle(agent) else ChatCommand.SetAgent(agent)
        val shown = NextAgent.picking(agent, transcript)?.takeIf { agent != transcript.harnesses?.current }
        val number = synchronized(this) {
            count += 1
            latest[key] = count
            count
        }
        _next.update { if (shown != null) it + (key to shown) else it - key }
        queue(key).trySend(Pick(number, command, done))
    }

    private fun queue(key: PaneKey): Channel<Pick> = synchronized(this) {
        queues.getOrPut(key) {
            Channel<Pick>(Channel.UNLIMITED).also { channel ->
                scope.launch {
                    for (pick in channel) {
                        val problem = send(key, pick.command)
                        val newest = synchronized(this@AgentPicks) { latest[key] == pick.number }
                        if (problem != null && newest) _next.update { it - key }
                        pick.done(problem)
                    }
                }
            }
        }
    }
}
