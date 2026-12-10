package org.sheprd.remote.ui.home

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.MarkChatRead
import androidx.compose.material.icons.filled.MarkChatUnread
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarOutline
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import org.sheprd.model.HomeRow
import org.sheprd.model.PaneKey
import org.sheprd.remote.ui.components.SwipeAction
import org.sheprd.remote.ui.theme.SheprdColors

/** What a row's Close asks about: a chat's pane, or a terminal agent's tab. */
internal data class CloseRequest(val key: PaneKey, val title: String, val wholeTab: Boolean)

/** The agent pane a row's Read and Favorite act on; none for an unnamed terminal agent. */
internal val HomeRow.agentPane: PaneKey?
    get() = when (this) {
        is HomeRow.Chat -> item.key
        is HomeRow.AgentTerminal -> item.agent?.pane?.let { PaneKey(computer.device, it) }
    }

/** What the row's Close would close, as iOS offers it. */
internal val HomeRow.closeRequest: CloseRequest?
    get() = when (this) {
        is HomeRow.Chat -> CloseRequest(item.key, item.chat.title, wholeTab = false)
        is HomeRow.AgentTerminal -> item.terminal.firstPane?.let {
            CloseRequest(PaneKey(computer.device, it.pane), item.terminal.label, wholeTab = true)
        }
    }

/** Read or Unread, then the star, pulled from the left edge as on iOS. */
@Composable
internal fun leadingSwipeActions(
    unread: Boolean,
    favorite: Boolean,
    onToggleRead: (() -> Unit)?,
    onToggleFavorite: (() -> Unit)?,
): List<SwipeAction> = buildList {
    if (onToggleRead != null) {
        add(
            SwipeAction(
                label = if (unread) "Read" else "Unread",
                icon = if (unread) Icons.Default.MarkChatRead else Icons.Default.MarkChatUnread,
                color = if (unread) Color(0xFF8E8E93) else Color(0xFF0A84FF),
                onClick = onToggleRead,
            ),
        )
    }
    if (onToggleFavorite != null) {
        add(
            SwipeAction(
                label = if (favorite) "Unfavorite" else "Favorite",
                icon = if (favorite) Icons.Default.StarOutline else Icons.Default.Star,
                color = SheprdColors.PrWaiting,
                contentColor = Color(0xFF1F1A10),
                onClick = onToggleFavorite,
            ),
        )
    }
}

/** The red Close pulled from the right edge; it only asks. */
@Composable
internal fun trailingSwipeActions(request: CloseRequest?, onAsk: (CloseRequest) -> Unit): List<SwipeAction> {
    request ?: return emptyList()
    return listOf(
        SwipeAction(
            label = "Close",
            icon = Icons.Default.Close,
            color = MaterialTheme.colorScheme.error,
            contentColor = MaterialTheme.colorScheme.onError,
            onClick = { onAsk(request) },
        ),
    )
}

/** Asks before closing what a row's swipe offered. */
@Composable
internal fun CloseAgentDialog(request: CloseRequest, onConfirm: () -> Unit, onDismiss: () -> Unit) {
    val title = request.title.ifBlank { "this tab" }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Close $title?") },
        text = {
            Text(
                if (request.wholeTab) "The tab closes in Sheprd with everything running in it."
                else "Its pane closes in Sheprd and the agent stops.",
            )
        },
        confirmButton = {
            TextButton(onClick = onConfirm) {
                Text(if (request.wholeTab) "Close Tab" else "Close Chat", color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}
