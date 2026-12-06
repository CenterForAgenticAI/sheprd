package org.sheprd.remote.ui.chat

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.Close
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.PaneKey

/**
 * The agent message whose suggestion the person dismissed, per chat, for as long as the
 * app runs, so the pill stays away when they leave the chat and come back.
 */
internal object NextStepDismissals {
    private val dismissed = mutableStateMapOf<PaneKey, Long>()

    fun of(key: PaneKey): Long? = dismissed[key]

    fun dismiss(key: PaneKey, entry: Long) {
        dismissed[key] = entry
    }
}

/**
 * The agent's suggested next message as a pill above the composer row: tap it or ↑ to send
 * it, long-press to edit it in the composer, ✕ to dismiss it.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun NextStepPill(
    text: String,
    onSend: () -> Unit,
    onEdit: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val label = "Send suggested next message: $text"
    val shape = RoundedCornerShape(28.dp)
    Surface(
        shape = shape,
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .combinedClickable(
                onClickLabel = "Send",
                onLongClickLabel = "Edit",
                onLongClick = onEdit,
                onClick = onSend,
            )
            .semantics { contentDescription = label },
    ) {
        Row(
            modifier = Modifier.padding(start = 18.dp, end = 6.dp, top = 6.dp, bottom = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Column(modifier = Modifier.weight(1f).clearAndSetSemantics {}) {
                Text(
                    "Next",
                    style = MaterialTheme.typography.labelSmall,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSecondaryContainer.copy(alpha = 0.72f),
                )
                Text(
                    text,
                    style = MaterialTheme.typography.bodyMedium,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            IconButton(onClick = onDismiss) {
                Icon(Icons.Default.Close, contentDescription = "Dismiss suggestion", modifier = Modifier.size(18.dp))
            }
            FilledIconButton(onClick = onSend) {
                Icon(Icons.Default.ArrowUpward, contentDescription = label)
            }
        }
    }
}
