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
import org.sheprd.model.AgentRole
import org.sheprd.model.PaneKey
import org.sheprd.model.RoleBrief
import org.sheprd.model.Roles
import org.sheprd.model.Transcript

/** How long a picked role shows before the chat says it took. */
private const val PICK_SHOWS_MS = 5_000L

/**
 * The role a chat's agent acts in, as its screen shows it. One just picked
 * shows at once, until the chat answers with its own or refuses it.
 */
internal class ChatRole(private val scope: CoroutineScope, private val send: suspend (RoleBrief?) -> String?) {
    private class Pick(val role: AgentRole?)

    private var pick by mutableStateOf<Pick?>(null)
    private var known by mutableStateOf<Roles?>(null)
    private var enabled by mutableStateOf(false)

    val role: AgentRole? get() = pick.let { if (it != null) it.role else known?.current }

    /** A chat whose program has roles, when they are on or it is already in one. */
    val offered: Boolean get() = known != null && (enabled || role != null || pick != null)

    fun follow(roles: Roles?, enabled: Boolean) {
        if (roles != known) pick = null
        known = roles
        this.enabled = enabled
    }

    fun pick(brief: RoleBrief?) {
        val shown = Pick(brief?.role)
        pick = shown
        scope.launch {
            // The change normally beats this; it only ends a pick that changed nothing.
            if (send(brief) == null) delay(PICK_SHOWS_MS)
            if (pick === shown) pick = null
        }
    }

    /** The title's badge, only while in a role: the session sheet picks the first. */
    fun ribbon(canPick: Boolean, onPick: () -> Unit): RibbonRole? =
        role?.takeIf { offered }?.let { RibbonRole(it, onPick.takeIf { canPick }) }
}

@Composable
internal fun rememberChatRole(
    key: PaneKey,
    transcript: Transcript?,
    enabled: Boolean,
    send: suspend (RoleBrief?) -> String?,
): ChatRole {
    val scope = rememberCoroutineScope()
    val sending by rememberUpdatedState(send)
    val state = remember(key) { ChatRole(scope) { sending(it) }.also { it.follow(transcript?.roles, enabled) } }
    LaunchedEffect(state, transcript?.roles, enabled) { state.follow(transcript?.roles, enabled) }
    return state
}
