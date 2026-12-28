package org.sheprd.remote.ui.chat

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Terminal
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import org.sheprd.model.NextSuggestion
import org.sheprd.model.PaneKey
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.theme.LocalCodeFontFamily

/**
 * The agent message whose suggestion the person dismissed, per chat, for as long as the
 * app runs, so the pill stays away when they leave the chat and come back.
 */
internal object NextStepDismissals {
    data class Dismissal(val entry: Long, val hints: Set<String>)

    private val dismissed = mutableStateMapOf<PaneKey, Dismissal>()

    fun of(key: PaneKey): Dismissal? = dismissed[key]

    fun dismiss(key: PaneKey, entry: Long, hints: Set<String>) {
        dismissed[key] = Dismissal(entry, hints)
    }
}

/**
 * The agent's suggested next messages above the composer row. One shows as [NextStepPill];
 * several show under a "Suggested next" header with one ✕ dismissing them all, the main
 * one filled and the others outlined, each sending its own text on tap and editing it in
 * the composer on long-press. While [adding], both gestures append to the draft. One that
 * runs a command shows it under its label, and a terminal in place of ↑ when the chat [runs] it.
 */
@Composable
internal fun NextStepSuggestions(
    suggestions: List<NextSuggestion>,
    onSend: (NextSuggestion) -> Unit,
    onEdit: (List<NextSuggestion>) -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    adding: Boolean = false,
    runs: Boolean = false,
) {
    if (suggestions.isEmpty()) return
    if (!adding && suggestions.size == 1) {
        val step = suggestions.first()
        NextStepPill(
            step.label,
            onSend = { onSend(step) },
            onEdit = { onEdit(listOf(step)) },
            onDismiss = onDismiss,
            modifier = modifier,
            command = step.run,
            runs = runs,
        )
        return
    }
    Column(modifier = modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                if (adding) "Add to draft" else "Next · Hold to combine",
                style = MaterialTheme.typography.labelMedium,
                fontWeight = FontWeight.SemiBold,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.weight(1f).padding(start = 18.dp),
            )
            if (suggestions.size > 1) {
                TextButton(onClick = { onEdit(suggestions) }) { Text("Add all") }
            }
            IconButton(onClick = onDismiss) {
                Icon(Icons.Default.Close, contentDescription = "Dismiss suggestions", modifier = Modifier.size(18.dp))
            }
        }
        suggestions.forEachIndexed { index, step ->
            NextStepRow(
                step.label,
                command = step.run,
                runs = runs,
                main = index == 0 && !adding,
                adding = adding,
                onSend = { onSend(step) },
                onEdit = { onEdit(listOf(step)) },
            )
        }
    }
}

/** One of several suggestions: the main one filled with a filled ↑, another outlined with a plain ↑. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun NextStepRow(
    text: String,
    command: String?,
    runs: Boolean,
    main: Boolean,
    adding: Boolean,
    onSend: () -> Unit,
    onEdit: () -> Unit,
) {
    val label = if (adding) "Add to draft: $text" else suggestionDescription(text, command, runs)
    val shape = RoundedCornerShape(24.dp)
    Surface(
        shape = shape,
        color = if (main) MaterialTheme.colorScheme.secondaryContainer else MaterialTheme.colorScheme.surface,
        contentColor = if (main) MaterialTheme.colorScheme.onSecondaryContainer else MaterialTheme.colorScheme.onSurface,
        border = if (main) null else BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        modifier = Modifier
            .fillMaxWidth()
            .clip(shape)
            .combinedClickable(
                onClickLabel = if (adding) "Add to draft" else suggestionAction(command, runs),
                onLongClickLabel = "Add to draft",
                onLongClick = onEdit,
                onClick = if (adding) onEdit else onSend,
            )
            .semantics { contentDescription = label },
    ) {
        Row(
            modifier = Modifier.padding(start = 18.dp, end = 6.dp, top = 4.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            SuggestionText(text, command, Modifier.weight(1f).clearAndSetSemantics {})
            // The entire row, including its icon, handles both gestures.
            if (main) {
                SendIcon(suggestionIcon(command, runs))
            } else {
                Icon(
                    if (adding) Icons.Default.Add else suggestionIcon(command, runs),
                    contentDescription = null,
                    modifier = Modifier.padding(Tokens.Space.l).size(Tokens.Icon.lg),
                )
            }
        }
    }
}

/**
 * The agent's suggested next message as a pill above the composer row: tap it or ↑ to send
 * it, long-press to edit it in the composer, ✕ to dismiss it. One that runs a [command]
 * shows it, and a terminal in place of ↑ when the chat [runs] it.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun NextStepPill(
    text: String,
    onSend: () -> Unit,
    onEdit: () -> Unit,
    onDismiss: () -> Unit,
    modifier: Modifier = Modifier,
    command: String? = null,
    runs: Boolean = false,
) {
    val label = suggestionDescription(text, command, runs)
    val shape = RoundedCornerShape(28.dp)
    Surface(
        shape = shape,
        color = MaterialTheme.colorScheme.secondaryContainer,
        contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .combinedClickable(
                onClickLabel = suggestionAction(command, runs),
                onLongClickLabel = "Add to draft",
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
                SuggestionText(text, command)
            }
            IconButton(onClick = onDismiss) {
                Icon(Icons.Default.Close, contentDescription = "Dismiss suggestion", modifier = Modifier.size(18.dp))
            }
            SendIcon(suggestionIcon(command, runs))
        }
    }
}

/**
 * Whole, never ellipsized: a tap sends every word, or runs all of the [command], so every
 * word shows.
 */
@Composable
private fun SuggestionText(text: String, command: String?, modifier: Modifier = Modifier) {
    Column(modifier) {
        Text(text, style = MaterialTheme.typography.bodyMedium)
        command?.let {
            Text(
                it,
                style = MaterialTheme.typography.bodySmall,
                fontFamily = LocalCodeFontFamily.current,
                color = LocalContentColor.current.copy(alpha = 0.72f),
            )
        }
    }
}

private fun suggestionIcon(command: String?, runs: Boolean): ImageVector =
    if (command != null && runs) Icons.Default.Terminal else Icons.Default.ArrowUpward

private fun suggestionAction(command: String?, runs: Boolean): String =
    if (command != null && runs) "Run" else "Send"

private fun suggestionDescription(text: String, command: String?, runs: Boolean): String =
    if (command != null && runs) "Run suggested command: $text. $command" else "Send suggested next message: $text"

/** Leave both tap and hold to the parent, even over the icon. */
@Composable
private fun SendIcon(icon: ImageVector) {
    Icon(
        icon,
        contentDescription = null,
        tint = MaterialTheme.colorScheme.onPrimary,
        modifier = Modifier.padding(Tokens.Space.xs).size(Tokens.Size.composerButton)
            .background(MaterialTheme.colorScheme.primary, CircleShape).padding(Tokens.Space.m),
    )
}
