package org.sheprd.remote.ui.chat

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.sheprd.model.ChatCommand
import org.sheprd.model.PaneKey
import org.sheprd.model.TimeLimit
import org.sheprd.model.Transcript

/** How long a limit just set shows before the chat says it took. */
private const val SET_SHOWS_MS = 5_000L

/**
 * When Sheprd stops the chat's agent, as its screen shows it. A limit just
 * set shows at once, until the chat answers with its own or refuses it.
 */
internal class ChatTimer(
    private val scope: CoroutineScope,
    private val now: () -> Long = System::currentTimeMillis,
    private val send: suspend (ChatCommand) -> String?,
) {
    private class Asked(val limit: TimeLimit?)

    private var asked by mutableStateOf<Asked?>(null)
    private var known by mutableStateOf<TimeLimit?>(null)

    val limit: TimeLimit? get() = asked.let { if (it != null) it.limit else known }

    fun follow(limit: TimeLimit?) {
        if (limit != known) asked = null
        known = limit
    }

    fun set(seconds: Long?) =
        ask(ChatCommand.SetTimeLimit(seconds), seconds?.let { TimeLimit(now() + it * 1000) })

    /** Adds [TimeLimit.STEP] to a running limit. */
    fun extend() {
        val running = limit?.takeUnless { it.reached } ?: return
        ask(ChatCommand.ExtendTimeLimit(TimeLimit.STEP), running.extended())
    }

    private fun ask(command: ChatCommand, limit: TimeLimit?) {
        val shown = Asked(limit)
        asked = shown
        scope.launch {
            // The change normally beats this; it only ends one that changed nothing.
            if (send(command) == null) delay(SET_SHOWS_MS)
            if (asked === shown) asked = null
        }
    }
}

@Composable
internal fun rememberChatTimer(key: PaneKey, transcript: Transcript?, send: suspend (ChatCommand) -> String?): ChatTimer {
    val scope = rememberCoroutineScope()
    val sending by rememberUpdatedState(send)
    val state = remember(key) { ChatTimer(scope) { sending(it) }.also { it.follow(transcript?.timeLimit) } }
    LaunchedEffect(state, transcript?.timeLimit) { state.follow(transcript?.timeLimit) }
    return state
}
