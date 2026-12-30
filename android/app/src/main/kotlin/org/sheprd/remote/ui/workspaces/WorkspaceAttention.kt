package org.sheprd.remote.ui.workspaces

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import org.sheprd.model.HomeRow
import org.sheprd.model.PaneKey
import org.sheprd.model.RowLines
import org.sheprd.model.WorkspaceAttention
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.ui.account.LocalTabChrome
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.design.ChatAgentRow
import org.sheprd.remote.ui.design.TabHeader
import org.sheprd.remote.ui.design.TerminalAgentRow
import org.sheprd.remote.ui.design.Tokens

@Composable
internal fun WorkspaceAttentionList(
    state: FleetUiState,
    settings: UserSettings,
    shown: Set<String>,
    computer: String?,
    onOpenChat: (PaneKey, String) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
    onClear: () -> Unit,
) {
    BackHandler(onBack = onClear)
    val attention = remember(state, shown) { WorkspaceAttention(shown, state.chatItems, state.terminalItems) }
    val title = RowLines.clamp(settings.titleLines)
    val detail = RowLines.clamp(settings.detailLines)
    Column(Modifier.fillMaxSize()) {
        TabHeader {
            IconButton(onClick = onClear) {
                Icon(Icons.Default.Close, contentDescription = "Clear Needs you filter")
            }
            Text(
                computer?.let { "Needs you · $it" } ?: "Needs you",
                style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis,
            )
        }
        LazyColumn(
            contentPadding = PaddingValues(
                start = Tokens.Space.l, end = Tokens.Space.l, top = Tokens.Space.s,
                bottom = Tokens.Space.s + LocalTabChrome.current.bottomInset,
            ),
            verticalArrangement = Arrangement.spacedBy(Tokens.Space.s),
        ) {
            if (attention.requests.isEmpty() && attention.replies.isEmpty()) {
                item { EmptyStateView("Nothing needs you", "Requests and unread replies appear here.") }
            }
            for ((heading, rows) in listOf("Waiting for you" to attention.requests, "Unread replies" to attention.replies)) {
                if (rows.isEmpty()) continue
                item(key = heading) { Text(heading, style = MaterialTheme.typography.titleSmall) }
                items(rows, key = { "${it.id}:${it.paneKey?.pane}" }) { row ->
                    when (row) {
                        is HomeRow.Chat -> ChatAgentRow(row.item, title, detail,
                            onClick = { onOpenChat(row.item.key, row.item.chat.title) })
                        is HomeRow.AgentTerminal -> TerminalAgentRow(row.item, title, detail,
                            onClick = {
                                row.paneKey?.let { key ->
                                    if (row.item.opensAsChat) onOpenChat(key, row.item.title)
                                    else onOpenTerm(key, row.item.title)
                                }
                            })
                    }
                }
            }
        }
    }
}
