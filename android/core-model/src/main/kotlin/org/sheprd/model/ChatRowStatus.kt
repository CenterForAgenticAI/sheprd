package org.sheprd.model

import kotlin.math.abs

/** What a chat row's status line says the chat is doing; each has its own glyph. */
enum class ChatRowState {
    WORKING,
    ASKING,
    SIGN_IN,
    FAILED,

    /** Its turn is over, while work it started runs on. */
    BACKGROUND,

    /** It finished and nobody has read it yet. */
    FINISHED,
    STARTING,
    IDLE,

    /** A managed agent is done, and its caller knows. */
    REPORTED,
}

/** A chat row's status line, its rail, and what the row offers for it. */
data class ChatRowStatus(
    val state: ChatRowState,
    val text: String,
    /** Whether [text] tells the time, so the row does not repeat it. */
    val tellsTime: Boolean = false,
    /** Whether the row offers to restart the agent. */
    val restarts: Boolean = false,
) {
    /** The leading rail's status; null draws none. */
    val rail: Home.AgentStatus?
        get() = when (state) {
            ChatRowState.ASKING, ChatRowState.SIGN_IN, ChatRowState.FAILED -> Home.AgentStatus.BLOCKED
            ChatRowState.WORKING, ChatRowState.BACKGROUND -> Home.AgentStatus.WORKING
            ChatRowState.FINISHED -> Home.AgentStatus.DONE
            ChatRowState.STARTING, ChatRowState.IDLE, ChatRowState.REPORTED -> null
        }

    /** A dashed rail: only work left behind by the turn still runs. */
    val dashedRail: Boolean get() = state == ChatRowState.BACKGROUND

    companion object {
        /** The longest start of a failure's message a row keeps; the row cuts it to its width. */
        private const val MAX_FAILURE = 200

        /** The line of a chat at rest while [count] agents it manages work. */
        fun waiting(count: Int) =
            ChatRowStatus(ChatRowState.BACKGROUND, if (count == 1) "Waiting on 1 agent" else "Waiting on $count agents")

        /** The short line [chat] has under the chat whose agent runs it: done means its caller has the answer. */
        fun worker(chat: Home.ChatRow, nowMs: Long): ChatRowStatus {
            val status = of(chat, nowMs)
            val endedMs = chat.summary?.lastTurnEndedMs?.takeIf { it > 0L }
            return when (status.state) {
                ChatRowState.IDLE, ChatRowState.FINISHED -> when {
                    // Its caller hears once what it left running ends.
                    (chat.summary?.running ?: 0) > 0 -> status.copy(state = ChatRowState.BACKGROUND)
                    endedMs != null -> ChatRowStatus(ChatRowState.REPORTED, "Reported ${ago(endedMs, nowMs)}", tellsTime = true)
                    status.state == ChatRowState.FINISHED -> ChatRowStatus(ChatRowState.REPORTED, "Reported")
                    else -> status
                }
                ChatRowState.ASKING -> ChatRowStatus(ChatRowState.ASKING, "Needs you")
                ChatRowState.SIGN_IN -> ChatRowStatus(ChatRowState.SIGN_IN, "Needs sign-in")
                ChatRowState.FAILED -> ChatRowStatus(ChatRowState.FAILED, "Failed")
                else -> status
            }
        }

        /** Where [chat] stands at [nowMs], in the words its row shows. */
        fun of(chat: Home.ChatRow, nowMs: Long): ChatRowStatus {
            val summary = chat.summary
            val endedMs = summary?.lastTurnEndedMs?.takeIf { it > 0L }
            return when (standing(chat)) {
                Home.Standing.WORKING -> {
                    val startedMs = summary?.turnStartedMs
                    ChatRowStatus(
                        ChatRowState.WORKING,
                        if (startedMs == null) "Working" else "Working · ${elapsed(startedMs, nowMs)}",
                        tellsTime = startedMs != null,
                    )
                }

                Home.Standing.ASKING ->
                    // A blocked chat that sent no question, as from an older
                    // computer, may wait on something else.
                    if (summary?.question != null || summary?.standing == Home.Standing.ASKING) {
                        ChatRowStatus(ChatRowState.ASKING, "Question · needs an answer")
                    } else {
                        ChatRowStatus(ChatRowState.ASKING, Home.AgentStatus.BLOCKED.label)
                    }

                Home.Standing.SIGN_IN -> ChatRowStatus(ChatRowState.SIGN_IN, "Sign in to continue")

                Home.Standing.FAILED -> {
                    val failed = summary?.status as? TranscriptStatus.Failed
                    val message = failed?.message.orEmpty().trim().take(MAX_FAILURE).replace(Regex("\\s+"), " ")
                    ChatRowStatus(
                        ChatRowState.FAILED,
                        if (message.isEmpty()) "Failed" else "Failed · $message",
                        restarts = failed?.restarts == true,
                    )
                }

                Home.Standing.STARTING -> ChatRowStatus(ChatRowState.STARTING, "Starting…")

                else -> {
                    val running = summary?.running ?: 0
                    val finished = chat.unread == true || chat.status == Home.AgentStatus.DONE
                    when {
                        running > 0 && finished -> ChatRowStatus(ChatRowState.FINISHED, "Finished · $running still running")
                        running > 0 -> ChatRowStatus(ChatRowState.BACKGROUND, "Idle · $running still running")
                        finished && endedMs != null ->
                            ChatRowStatus(ChatRowState.FINISHED, "Finished ${ago(endedMs, nowMs)}", tellsTime = true)
                        finished -> ChatRowStatus(ChatRowState.FINISHED, "Finished")
                        endedMs != null -> ChatRowStatus(ChatRowState.IDLE, "Idle · ${ago(endedMs, nowMs)}", tellsTime = true)
                        else -> ChatRowStatus(ChatRowState.IDLE, "Idle")
                    }
                }
            }
        }

        /** What the computer says of the chat, else what its status and question say; never `OTHER`. */
        internal fun standing(chat: Home.ChatRow): Home.Standing {
            val summary = chat.summary ?: return standing(chat.status)
            val told = summary.standing?.takeIf { it != Home.Standing.OTHER } ?: when {
                summary.question != null -> Home.Standing.ASKING
                else -> when (summary.status) {
                    is TranscriptStatus.Working -> Home.Standing.WORKING
                    is TranscriptStatus.Failed -> Home.Standing.FAILED
                    is TranscriptStatus.Starting -> Home.Standing.STARTING
                    // The pane's own status may know more than an idle transcript.
                    is TranscriptStatus.Idle, is TranscriptStatus.Exited -> when (chat.status) {
                        Home.AgentStatus.BLOCKED -> Home.Standing.ASKING
                        Home.AgentStatus.WORKING -> if (summary.running > 0) Home.Standing.IDLE else Home.Standing.WORKING
                        else -> Home.Standing.IDLE
                    }
                }
            }
            // A transcript still on its way reads as starting; the pane's status is older but real.
            return if (told == Home.Standing.STARTING && !summary.connected) standing(chat.status) else told
        }

        private fun standing(status: Home.AgentStatus): Home.Standing = when (status) {
            Home.AgentStatus.BLOCKED -> Home.Standing.ASKING
            Home.AgentStatus.WORKING -> Home.Standing.WORKING
            Home.AgentStatus.DONE, Home.AgentStatus.IDLE -> Home.Standing.IDLE
            Home.AgentStatus.UNKNOWN -> Home.Standing.STARTING
        }

        /** How long a turn has run: `12s`, `4m 12s`, `1h 4m`. */
        private fun elapsed(startedMs: Long, nowMs: Long): String {
            val seconds = ((nowMs - startedMs) / 1000L).coerceAtLeast(0L)
            return when {
                seconds < 60L -> "${seconds}s"
                seconds < 3600L -> "${seconds / 60L}m ${seconds % 60L}s"
                else -> "${seconds / 3600L}h ${seconds % 3600L / 60L}m"
            }
        }

        private fun ago(timestampMs: Long, nowMs: Long): String =
            if (abs(nowMs - timestampMs) < 60_000L) "just now" else "${RowText.age(timestampMs, nowMs)} ago"
    }
}
