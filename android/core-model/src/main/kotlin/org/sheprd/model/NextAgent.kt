package org.sheprd.model

/**
 * An agent picked while the chat's agent answered, which the chat hands the
 * conversation to once that turn ends, for the next prompt.
 */
data class NextAgent(val agent: String, val turnStartedMs: Long?) {
    /** The agent still waiting in [transcript]: `null` once the turn ended or the chat runs it. */
    fun waiting(transcript: Transcript): String? =
        agent.takeIf {
            transcript.answering &&
                transcript.turn?.startedMs == turnStartedMs &&
                transcript.harnesses?.current != agent
        }

    companion object {
        /** The pick of [agent] during the turn [transcript] runs; `null` when none runs. */
        fun picking(agent: String, transcript: Transcript): NextAgent? =
            if (transcript.answering) NextAgent(agent, transcript.turn?.startedMs) else null
    }
}
