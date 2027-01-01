package org.sheprd.remote.ui.chat

import android.content.Context
import android.os.Build
import android.widget.Toast
import org.sheprd.model.ChatItem
import org.sheprd.model.ScreenLink
import org.sheprd.remote.data.ChatViewState
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.components.copyText

/** Recheck the row the menu was opened on, without opening or marking the chat read. */
internal fun FleetUiState.chatReference(selected: ChatItem): String? {
    val key = selected.key
    val machine = machines.firstOrNull { it.computer.device == key.device } ?: return null
    if (!machine.homeLive || machine.status != MachineLinkState.ONLINE ||
        machine.computer.fingerprint != selected.computer.fingerprint
    ) return null
    val row = machine.home?.workspaces?.asSequence()?.flatMap { it.chats.asSequence() }
        ?.firstOrNull { it.pane == key.pane } ?: return null
    val original = selected.chat.summary ?: return null
    val live = row.summary ?: return null
    if (original.threadId != live.threadId || original.epoch != live.epoch) return null
    return ScreenLink.chatReference(row, machine.computer)
}

/** The session sheet also has an attached transcript to verify. */
internal fun FleetUiState.sessionReference(selected: ChatItem, session: ChatViewState, expectedThread: String?): String? {
    if (session.key != selected.key || session.stale || !session.connected) return null
    val epoch = session.cursor?.epoch ?: return null
    val summary = selected.chat.summary ?: return null
    if (summary.epoch != null && !summary.epoch.equals(epoch, ignoreCase = true)) return null
    if (expectedThread != null && !ScreenLink.matches(summary, expectedThread, epoch)) return null
    return chatReference(selected)
}

internal fun Context.copyChatLink(reference: String?) {
    val message = when {
        reference == null -> "Reconnect to verify this chat before copying its link."
        !copyText(this, "Chat link", reference) -> "Couldn’t copy chat link"
        Build.VERSION.SDK_INT >= 33 -> return // Android displays its own copy confirmation.
        else -> "Chat link copied"
    }
    Toast.makeText(this, message, Toast.LENGTH_SHORT).show()
}
