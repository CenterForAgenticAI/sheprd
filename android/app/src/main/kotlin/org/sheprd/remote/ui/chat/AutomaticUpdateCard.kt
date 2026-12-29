package org.sheprd.remote.ui.chat

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.CallMerge
import androidx.compose.material.icons.automirrored.filled.CallSplit
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Memory
import androidx.compose.material.icons.filled.Storage
import androidx.compose.material.icons.filled.SwapHoriz
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.AutomaticUpdate

/**
 * An update Sheprd sent, as iOS `AutomaticUpdateCard` does: its news on the
 * header, opening in place to a line for each thing new, the pull request,
 * and the whole [text] the agent gets.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun AutomaticUpdateContent(
    update: AutomaticUpdate,
    text: String,
    modifier: Modifier = Modifier,
    onLongClick: (() -> Unit)? = null,
) {
    var open by rememberSaveable(text) { mutableStateOf(false) }
    val accent = MaterialTheme.colorScheme.primary
    val only = update.news.singleOrNull()
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 32.dp).combinedClickable(
                onClickLabel = if (open) "Hide the update" else "Show the update",
                onLongClick = onLongClick,
                onClick = { open = !open },
            ),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Icon(
                when {
                    update.isPullRequests -> Icons.AutoMirrored.Filled.CallMerge
                    update.isCpu || update.isMemory -> Icons.Default.Memory
                    update.isDisk -> Icons.Default.Storage
                    update.isMove -> Icons.Default.SwapHoriz
                    else -> Icons.AutoMirrored.Filled.CallSplit
                },
                contentDescription = update.name,
                tint = accent,
                modifier = Modifier.size(18.dp),
            )
            Text(
                text = (if (open) only?.subject else update.headline) ?: update.name,
                style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
                maxLines = if (open) Int.MAX_VALUE else 2,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            Icon(if (open) Icons.Default.KeyboardArrowUp else Icons.Default.KeyboardArrowDown, contentDescription = null)
        }
        if (open) AutomaticUpdateDetails(update, text)
    }
}

/**
 * What an opened update tells: a line for each thing new, the pull request,
 * and the whole [text] the agent gets. [named] names its one subject too,
 * where nothing above does; [run] is a button for the updates gathered
 * under it.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun AutomaticUpdateDetails(
    update: AutomaticUpdate,
    text: String,
    named: Boolean = false,
    run: Pair<String, () -> Unit>? = null,
) {
    var full by rememberSaveable(text) { mutableStateOf(false) }
    val links = LocalUriHandler.current
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        for (news in update.news) {
            if (named || update.news.size > 1) {
                Text(news.subject, style = MaterialTheme.typography.titleSmall)
            }
            for (item in news.items) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Box(Modifier.padding(top = 7.dp).size(6.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primary))
                    Text(item, style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            update.url?.let { url -> Button(onClick = { links.openUri(url) }) { Text("Open pull request") } }
            OutlinedButton(onClick = { full = !full }) { Text(if (full) "Hide full text" else "Full text") }
            run?.let { (label, toggle) -> OutlinedButton(onClick = toggle) { Text(label) } }
        }
        if (full) {
            SelectionContainer { Text(text, style = MaterialTheme.typography.bodySmall) }
        }
        Text(
            "Sent by Sheprd",
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
