package org.sheprd.remote.ui.chat

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import org.sheprd.model.OptionCategory
import org.sheprd.model.OptionKind
import org.sheprd.model.Transcript
import org.sheprd.remote.ui.components.EmptyStateView

/** The agent, its model, and its mode, as the line under a chat's title. */
internal val Transcript.ribbonLine: String
    get() {
        val model = options.firstOrNull { it.category == OptionCategory.MODEL }?.let { option ->
            (option.kind as? OptionKind.Select)?.let { kind ->
                kind.choices.firstOrNull { it.id == kind.current }?.name ?: kind.current
            }
        }
        val mode = modes?.let { all -> all.available.firstOrNull { it.id == all.current }?.name }
        return listOfNotNull(agent, model, mode).joinToString(" · ")
    }

/** A chat nothing was said in yet. */
@Composable
internal fun EmptyChat() {
    EmptyStateView(
        title = "Start the conversation",
        subtitle = "Send a prompt below to get this agent working.",
        icon = Icons.Rounded.AutoAwesome,
        accent = MaterialTheme.colorScheme.primary,
        compact = true,
        modifier = Modifier.padding(top = 36.dp),
    )
}

/** A line the agent's program said, rather than the agent. */
@Composable
internal fun ChatNotice(text: String) {
    Surface(
        color = MaterialTheme.colorScheme.surfaceVariant,
        shape = MaterialTheme.shapes.medium,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(text, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(10.dp))
    }
}
