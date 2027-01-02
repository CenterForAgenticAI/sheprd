package org.sheprd.remote.data

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.sheprd.model.PaneKey

/** A close belongs to one confirmation, even if a pane is closed again after Undo. */
internal class ChatCloses {
    data class Target(val workspace: String, val tab: String, val epoch: String?)
    class Pending(val key: PaneKey, val title: String, val target: Target, val due: Long)

    private val pending = MutableStateFlow(emptyList<Pending>())
    val offers = pending.asStateFlow()

    @Synchronized
    fun begin(key: PaneKey, title: String, target: Target, now: Long): Pending? {
        if (pending.value.any { it.key == key }) return null
        val close = Pending(key, title, target, now + WINDOW_MS)
        pending.value += close
        return close
    }

    @Synchronized
    fun undo(close: Pending): Boolean {
        if (close !in pending.value) return false
        pending.value -= close
        return true
    }

    @Synchronized
    fun keepOpen(key: PaneKey) {
        pending.value = pending.value.filterNot { it.key == key }
    }

    @Synchronized
    fun disconnected(device: String): Boolean {
        val before = pending.value
        pending.value = before.filterNot { it.key.device == device }
        return before.size != pending.value.size
    }

    /** Leave the chat running if the phone slept or the pane changed hands. */
    @Synchronized
    fun finish(close: Pending, current: Target?, now: Long): Boolean {
        if (!undo(close)) return false
        check(current == close.target && now in close.due..(close.due + 2_000L)) {
            "The chat or connection changed. Check the chat and try again."
        }
        return true
    }

    companion object {
        const val WINDOW_MS = 10_000L

        fun target(state: FleetUiState, key: PaneKey): Target? {
            val machine = state.machines.firstOrNull { it.computer.device == key.device } ?: return null
            if (!machine.homeLive || machine.status != MachineLinkState.ONLINE) return null
            for (workspace in machine.home?.workspaces.orEmpty()) {
                val chat = workspace.chats.firstOrNull { it.pane == key.pane } ?: continue
                return Target(workspace.id, chat.tab, chat.summary?.epoch)
            }
            return null
        }
    }
}
