package org.sheprd.remote.ui.home

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.Star
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import org.sheprd.model.AgentSort
import org.sheprd.model.ChatItem
import org.sheprd.model.HomeRow
import org.sheprd.model.RowText
import org.sheprd.model.TerminalItem
import org.sheprd.remote.ui.components.SwipeActionsRow
import org.sheprd.remote.ui.design.ChatAgentRow
import org.sheprd.remote.ui.design.ChatRowMenu
import org.sheprd.remote.ui.design.TerminalAgentRow
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.WorkerRow
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.theme.SheprdColors

private val BUILTIN_SECTION_IDS = setOf("starred", "needs_you", "working", "idle")

@Composable
internal fun AgentSectionHeader(
    section: AgentSort.Section,
    folded: Boolean,
    isFirst: Boolean,
    onToggle: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val isWorkspaceGroup = section.id !in BUILTIN_SECTION_IDS && " · " in section.title
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(top = if (isFirst) 4.dp else 14.dp, bottom = 6.dp)
            .clip(MaterialTheme.shapes.small)
            .clickable(onClick = onToggle)
            .padding(vertical = 4.dp, horizontal = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        Icon(
            imageVector = if (folded) Icons.Default.ChevronRight else Icons.Default.ExpandMore,
            contentDescription = if (folded) "Expand ${section.title}" else "Collapse ${section.title}",
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(16.dp),
        )
        when (section.id) {
            "starred" -> Icon(Icons.Default.Star, contentDescription = null, tint = SheprdColors.PrWaiting, modifier = Modifier.size(14.dp))
            "needs_you" -> Box(Modifier.size(8.dp).clip(CircleShape).background(SheprdColors.StatusBlocked))
            "working" -> Box(Modifier.size(8.dp).clip(CircleShape).background(SheprdColors.StatusWorking))
            "idle" -> Box(Modifier.size(8.dp).clip(CircleShape).background(SheprdColors.StatusDone))
        }
        if (isWorkspaceGroup) {
            val sep = section.title.lastIndexOf(" · ")
            val wsTitle = section.title.substring(0, sep)
            val hostName = section.title.substring(sep + 3)
            val titleColor = MaterialTheme.colorScheme.onSurface
            val sepColor = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f)
            val hostColor = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.8f)
            Text(
                text = buildAnnotatedString {
                    withStyle(SpanStyle(fontWeight = FontWeight.SemiBold, color = titleColor)) {
                        append(wsTitle)
                    }
                    withStyle(SpanStyle(color = sepColor)) {
                        append(" · ")
                    }
                    withStyle(SpanStyle(fontStyle = FontStyle.Italic, fontWeight = FontWeight.Normal, color = hostColor)) {
                        append(hostName)
                    }
                },
                style = MaterialTheme.typography.labelLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        } else {
            Text(
                text = section.title,
                style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold),
                color = if (section.id == "needs_you") Tokens.StatusInk.blocked.current else MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
        Text(
            text = section.countLabel,
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** Keep the hairline fixed while the card slides to reveal its actions. */
@Composable
internal fun Modifier.agentDivider(position: GroupRowShape): Modifier {
    if (position.bottom != RowEdge.DIVIDER) return this
    val color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f)
    return drawWithContent {
        drawContent()
        val inset = Tokens.Space.xl.toPx()
        val y = size.height - 0.5f
        drawLine(color, Offset(inset, y), Offset(size.width - inset, y))
    }
}

@Composable
internal fun ChatListCard(
    item: ChatItem,
    offline: Boolean,
    showsWorkspace: Boolean,
    position: GroupRowShape,
    titleLines: Int,
    detailLines: Int,
    onClick: () -> Unit,
    onManageLabels: (() -> Unit)? = null,
    onFilterLabel: ((String) -> Unit)? = null,
    onToggleFavorite: () -> Unit,
    onToggleRead: () -> Unit,
    onSummarize: () -> Unit,
    onCopyLink: (() -> Unit)? = null,
    onSelect: (() -> Unit)? = null,
    onOpenWorkspace: () -> Unit,
    onRestart: suspend () -> String?,
    onAskClose: (CloseRequest) -> Unit,
) {
    val shape = position.shape
    SwipeActionsRow(
        leading = leadingSwipeActions(item.unread, item.favorite, onToggleRead, onToggleFavorite),
        trailing = trailingSwipeActions(HomeRow.Chat(item).closeRequest, onAskClose),
        shape = shape,
        modifier = Modifier.agentDivider(position),
    ) { actionsModifier ->
        ChatAgentRow(
            item = item,
            titleLines = titleLines,
            detailLines = detailLines,
            offline = offline,
            showsWorkspace = showsWorkspace,
            showsPullRequest = true,
            onClick = onClick,
            onToggleFavorite = onToggleFavorite,
            onManageLabels = onManageLabels,
            onFilterLabel = onFilterLabel,
            onSummarize = onSummarize,
            onCopyLink = onCopyLink,
            onSelect = onSelect,
            onToggleRead = onToggleRead,
            onOpenWorkspace = onOpenWorkspace,
            onRestart = onRestart,
            shape = shape,
            containerColor = MaterialTheme.colorScheme.surfaceContainer,
            cardModifier = actionsModifier,
        )
    }
}

@Composable
internal fun AgentTerminalCard(
    item: TerminalItem,
    offline: Boolean,
    showsWorkspace: Boolean,
    position: GroupRowShape,
    titleLines: Int,
    detailLines: Int,
    onClick: () -> Unit,
    onManageLabels: (() -> Unit)? = null,
    onFilterLabel: ((String) -> Unit)? = null,
    onToggleFavorite: (() -> Unit)? = null,
    onOpenWorkspace: (() -> Unit)? = null,
    onToggleRead: (() -> Unit)? = null,
    onAskClose: (CloseRequest) -> Unit = {},
) {
    val shape = position.shape
    SwipeActionsRow(
        leading = leadingSwipeActions(item.unread, item.favorite, onToggleRead, onToggleFavorite),
        trailing = trailingSwipeActions(HomeRow.AgentTerminal(item).closeRequest, onAskClose),
        shape = shape,
        modifier = Modifier.agentDivider(position),
    ) { actionsModifier ->
        TerminalAgentRow(
            item = item,
            titleLines = titleLines,
            detailLines = detailLines,
            offline = offline,
            showsWorkspace = showsWorkspace,
            showsPullRequest = true,
            onClick = onClick,
            onToggleFavorite = onToggleFavorite,
            onManageLabels = onManageLabels,
            onFilterLabel = onFilterLabel,
            onOpenWorkspace = onOpenWorkspace,
            shape = shape,
            containerColor = MaterialTheme.colorScheme.surfaceContainer,
            cardModifier = actionsModifier,
        )
    }
}

/** A managed agent under its caller, with the same swipes as a row of its own. */
@Composable
internal fun WorkerCard(
    entry: HomeEntry.Worker,
    position: GroupRowShape,
    arrives: Boolean,
    offline: Boolean,
    onSelect: () -> Unit,
    onSummarize: () -> Unit,
    onCopyLink: () -> Unit,
    onOpenWorkspace: () -> Unit,
    onClick: () -> Unit,
    onManageLabels: () -> Unit,
    onToggleFavorite: () -> Unit,
    onToggleRead: () -> Unit,
    onAskClose: (CloseRequest) -> Unit,
) {
    val item = entry.item
    val shape = position.shape
    SwipeActionsRow(
        leading = leadingSwipeActions(item.unread, item.favorite, onToggleRead, onToggleFavorite),
        trailing = trailingSwipeActions(HomeRow.Chat(item).closeRequest, onAskClose),
        shape = shape,
        modifier = Modifier.agentDivider(position),
    ) { actionsModifier ->
        var menuOpen by remember(item.key, item.chat.summary?.threadId, item.chat.summary?.epoch) { mutableStateOf(false) }
        Box {
            WorkerRow(
                item = item,
                callerTitle = RowText.title(entry.caller),
                first = entry.first,
                continues = entry.continues,
                onClick = onClick,
                onLongClick = { menuOpen = true },
                offline = offline,
                arrives = arrives,
                shape = shape,
                containerColor = MaterialTheme.colorScheme.surfaceContainer,
                modifier = actionsModifier,
            )
            ChatRowMenu(
                item, menuOpen, { menuOpen = false }, onManageLabels, onToggleFavorite,
                onSelect, onSummarize, onToggleRead, onOpenWorkspace, onCopyLink,
            )
        }
    }
}
