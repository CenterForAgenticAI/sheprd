package org.sheprd.remote.ui.chat

import android.text.format.DateFormat
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.CallMerge
import androidx.compose.material.icons.automirrored.filled.CallSplit
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Memory
import androidx.compose.material.icons.filled.Notifications
import androidx.compose.material.icons.filled.Storage
import androidx.compose.material.icons.filled.SwapHoriz
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import java.util.Date
import org.sheprd.model.AutomaticUpdate
import org.sheprd.model.UpdateDigest
import org.sheprd.model.UpdateLine
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current

/** What an update's words leave for the rules beside them, and their gap. */
private val RULE_ROOM = 48.dp

/** The glyph that starts an update's line. */
internal val UpdateDigest.icon: ImageVector
    get() = when {
        passed -> Icons.Default.Check
        failed -> Icons.Default.Close
        kind == "pull_requests" -> Icons.AutoMirrored.Filled.CallMerge
        kind == "workers" -> Icons.AutoMirrored.Filled.CallSplit
        kind == "cpu" || kind == "memory" -> Icons.Default.Memory
        kind == "disk" -> Icons.Default.Storage
        kind == "move" -> Icons.Default.SwapHoriz
        else -> Icons.Default.Notifications
    }

/** The ink of its glyph, and of the words of a failure. */
internal val UpdateDigest.color: Color
    @Composable get() = when {
        passed -> Tokens.ToneInk.ready.current
        failed -> Tokens.ToneInk.attention.current
        else -> MaterialTheme.colorScheme.primary
    }

/**
 * The line a turn an update woke starts with, as iOS `AutomaticUpdateLine`
 * draws it: a rule with the news and its time in it. It opens in place to
 * what the update tells, and [onRun] shows or hides the updates gathered
 * under it.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun AutomaticUpdateLine(
    line: UpdateLine,
    update: AutomaticUpdate?,
    text: String,
    onRun: (Boolean) -> Unit = {},
    onLongClick: (() -> Unit)? = null,
) {
    var open by rememberSaveable(text) { mutableStateOf(false) }
    val context = LocalContext.current
    val time = remember(line, context) {
        val clock = DateFormat.getTimeFormat(context)
        val to = line.toMs?.let { clock.format(Date(it)) }
        val from = line.fromMs?.takeIf { !line.isOpen }?.let { clock.format(Date(it)) }
        if (to != null && from != null && from != to) "$from – $to" else to
    }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
        Row(
            Modifier
                .fillMaxWidth()
                .heightIn(min = Tokens.Size.tapTargetAndroid)
                .testTag("update-line")
                .semantics { stateDescription = if (open) "Expanded" else "Collapsed" }
                .combinedClickable(
                    onClickLabel = if (open) "Hide the update" else "Show the update",
                    onLongClick = onLongClick,
                    onClick = { open = !open },
                ),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
        ) {
            HorizontalDivider(Modifier.weight(1f).testTag("update-rule"))
            Icon(line.digest.icon, contentDescription = null, tint = line.digest.color, modifier = Modifier.size(Tokens.Icon.sm))
            Text(
                text = listOfNotNull(line.digest.text, time).joinToString(" · "),
                style = MaterialTheme.typography.labelMedium,
                color = if (line.digest.failed) line.digest.color else MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = if (open) Int.MAX_VALUE else 2,
                overflow = TextOverflow.Ellipsis,
                // As wide as its words, so the rules share all that is left
                // and reach both edges; long words still leave them some.
                modifier = Modifier.layout { measurable, constraints ->
                    val room = (constraints.maxWidth - RULE_ROOM.roundToPx()).coerceAtLeast(0)
                    val words = measurable.measure(constraints.copy(minWidth = 0, maxWidth = room))
                    layout(words.width, words.height) { words.place(0, 0) }
                },
            )
            HorizontalDivider(Modifier.weight(1f).testTag("update-rule"))
        }
        if (open && update != null) {
            AutomaticUpdateDetails(
                update, text, named = true,
                run = line.takeIf { it.earlier > 0 }?.let {
                    (if (it.isOpen) "Hide ${it.earlier} earlier" else "Show ${it.earlier} earlier") to { onRun(!it.isOpen) }
                },
            )
        }
    }
}
