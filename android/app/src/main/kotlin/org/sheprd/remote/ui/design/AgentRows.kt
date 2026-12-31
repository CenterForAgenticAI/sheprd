package org.sheprd.remote.ui.design

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.InlineTextContent
import androidx.compose.foundation.text.appendInlineContent
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.automirrored.rounded.Label
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.MarkChatRead
import androidx.compose.material.icons.rounded.MarkChatUnread
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.StarOutline
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.Placeholder
import androidx.compose.ui.text.PlaceholderVerticalAlign
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.sheprd.model.ChatDetailKind
import org.sheprd.remote.ui.chat.color
import org.sheprd.remote.ui.chat.icon
import org.sheprd.model.ChatItem
import org.sheprd.model.ChatRowState
import org.sheprd.model.ChatRowStatus
import org.sheprd.model.Home
import org.sheprd.model.PlacePart
import org.sheprd.model.RowText
import org.sheprd.model.TerminalItem
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.components.MachineStatusBadge
import org.sheprd.remote.ui.components.relativeTimeLabel
import org.sheprd.remote.ui.components.rememberRowMarkdown
import org.sheprd.remote.ui.theme.SheprdColors

/** Quiet `worktree · host` text with merged worktrees tinted in merged purple. */
@Composable
fun PlaceText(
    parts: List<PlacePart>,
    modifier: Modifier = Modifier,
) {
    if (parts.isEmpty()) return
    val mergedColor = Tokens.ToneInk.merged.current
    val text = buildAnnotatedString {
        parts.forEachIndexed { index, part ->
            if (index > 0) append(" · ")
            if (part.merged) {
                withStyle(SpanStyle(color = mergedColor)) { append(part.text) }
            } else {
                append(part.text)
            }
        }
    }
    Text(
        text = text,
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

/** The workspace shares its line with the PR, the host with the agent's status. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun AgentRowFooter(
    computerName: String,
    workspace: Home.Workspace,
    tags: List<String>,
    showsComputer: Boolean,
    offline: Boolean,
    showsWorkspace: Boolean,
    showsPullRequest: Boolean,
    onManageLabels: (() -> Unit)?,
    onFilterLabel: ((String) -> Unit)?,
    status: (@Composable () -> Unit)?,
) {
    val showName = showsWorkspace && workspace.label.isNotBlank() && RowText.showsWorktree(workspace)
    val showHost = showsComputer && computerName.isNotBlank()
    val pr = if (showsPullRequest) workspace.pullRequest else null
    val unopened = if (showsPullRequest && pr == null) workspace.unopenedCommits?.takeIf { it > 0 } else null

    if (showName || pr != null || unopened != null || showHost || offline || status != null) {
        val caption = MaterialTheme.typography.labelSmall
        Layout(
            modifier = Modifier.fillMaxWidth().padding(top = Tokens.Space.xxs),
            content = {
                Box {
                    if (showName) {
                        Text(
                            text = workspace.label,
                            style = caption,
                            fontWeight = FontWeight.Normal,
                            color = if (workspace.merged) Tokens.ToneInk.merged.current else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Box {
                    if (pr != null) PullRequestPill(pr)
                    else if (unopened != null) UnopenedPrPill(unopened)
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s),
                ) {
                    if (showHost) {
                        Text(
                            modifier = Modifier.weight(1f, fill = false),
                            text = computerName,
                            style = caption,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    if (offline) MachineStatusBadge(MachineLinkState.OFFLINE)
                }
                Box { status?.invoke() }
            },
        ) { children, constraints ->
            val loose = constraints.copy(minWidth = 0, minHeight = 0)
            val width = constraints.maxWidth
            val gap = Tokens.Space.s.roundToPx()
            val lineGap = Tokens.Space.xxs.roundToPx()
            val badge = children[1].measure(loose)
            val room = if (badge.width > 0) width - badge.width - gap else width
            // Avoid wrapping the title a letter at a time beside a large badge.
            val stackBadge = showName && badge.width > 0 && room < caption.fontSize.toPx() * 4
            val name = children[0].measure(loose.copy(maxWidth = if (stackBadge) width else room.coerceAtLeast(0)))
            val host = children[2].measure(loose)
            val activity = children[3].measure(loose)
            val stackStatus = host.width > 0 && activity.width > 0 && host.width + gap + activity.width > width
            val titleHeight = if (stackBadge) name.height + lineGap + badge.height else maxOf(name.height, badge.height)
            val statusHeight = if (stackStatus) host.height + lineGap + activity.height else maxOf(host.height, activity.height)
            val statusTop = if (titleHeight > 0 && statusHeight > 0) titleHeight + lineGap else titleHeight
            layout(width, statusTop + statusHeight) {
                name.placeRelative(0, if (stackBadge) 0 else (titleHeight - name.height) / 2)
                val badgeY = if (stackBadge) name.height + lineGap else (titleHeight - badge.height) / 2
                badge.placeRelative(width - badge.width, badgeY)
                host.placeRelative(0, statusTop + if (stackStatus) 0 else (statusHeight - host.height) / 2)
                val activityY = if (stackStatus) host.height + lineGap else (statusHeight - activity.height) / 2
                activity.placeRelative(width - activity.width, statusTop + activityY)
            }
        }
    }

    if (tags.isNotEmpty()) {
        FlowRow(
            modifier = Modifier.fillMaxWidth().padding(top = 3.dp),
            horizontalArrangement = Arrangement.spacedBy(4.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            AgentTags(tags, onFilterLabel, onManageLabels)
        }
    }
}

/** Full-width preview line with an optional leading inline icon so wrapped lines use the full row width. */
@Composable
private fun IconPrefixedPreview(
    icon: ImageVector?,
    text: String,
    color: Color,
    maxLines: Int,
    spokenPrefix: String? = null,
    markdown: Boolean = false,
    /** Words before the text in a color of their own, such as the agent's role. */
    lead: Pair<String, Color>? = null,
) {
    val words = if (markdown) {
        rememberRowMarkdown(text, codeBg = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.5f))
    } else AnnotatedString(text)
    val shown = if (lead == null) words else buildAnnotatedString {
        withStyle(SpanStyle(color = lead.second, fontWeight = FontWeight.SemiBold)) { append(lead.first) }
        if (words.isNotEmpty()) append(" · ")
        append(words)
    }
    val modifier = if (spokenPrefix != null) {
        Modifier.fillMaxWidth().semantics { contentDescription = "$spokenPrefix: ${shown.text}" }
    } else {
        Modifier.fillMaxWidth()
    }
    if (icon == null) {
        Text(
            text = shown,
            style = MaterialTheme.typography.bodySmall,
            color = color,
            maxLines = maxLines,
            overflow = TextOverflow.Ellipsis,
            modifier = modifier,
        )
        return
    }
    val annotated = buildAnnotatedString {
        appendInlineContent("icon", "[icon]")
        append(" ")
        append(shown)
    }
    val inlineContent = mapOf(
        "icon" to InlineTextContent(
            Placeholder(width = 14.sp, height = 14.sp, placeholderVerticalAlign = PlaceholderVerticalAlign.TextCenter),
        ) {
            Icon(
                imageVector = icon,
                contentDescription = null,
                tint = color,
                modifier = Modifier.size(Tokens.Icon.xs),
            )
        },
    )
    Text(
        text = annotated,
        inlineContent = inlineContent,
        style = MaterialTheme.typography.bodySmall,
        color = color,
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
        modifier = modifier,
    )
}

/** Shared compact card container with a leading unread rail and uniform text edge across active and idle rows. */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun AgentRowCard(
    status: Home.AgentStatus,
    unread: Boolean,
    onClick: () -> Unit,
    onLongClick: (() -> Unit)? = null,
    shape: Shape = MaterialTheme.shapes.medium,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
    modifier: Modifier = Modifier,
    /** Draws the rail dashed: only work left behind by the turn still runs. */
    dashedRail: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) {
    val differentiateWithoutColor = rememberDifferentiateWithoutColor()
    val railStatus = RowText.unreadRail(status, unread)
    val haptics = LocalHapticFeedback.current
    val clickModifier = if (onLongClick != null) {
        Modifier.combinedClickable(
            onClick = onClick,
            onLongClick = {
                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                onLongClick()
            },
        )
    } else {
        Modifier.combinedClickable(onClick = onClick)
    }

    Card(
        modifier = modifier.fillMaxWidth().clip(shape).then(clickModifier),
        shape = shape,
        colors = CardDefaults.cardColors(containerColor = containerColor),
    ) {
        Box(modifier = Modifier.fillMaxWidth()) {
            if (railStatus != null) {
                if (differentiateWithoutColor) {
                    StatusRail(
                        status = railStatus,
                        label = "Unread",
                        dashed = dashedRail,
                        differentiateWithoutColor = true,
                        modifier = Modifier
                            .align(Alignment.TopStart)
                            .padding(start = 5.dp, top = 12.dp),
                    )
                } else {
                    Box(
                        modifier = Modifier
                            .matchParentSize()
                            .padding(start = 6.dp, top = 10.dp, bottom = 10.dp),
                    ) {
                        StatusRail(
                            status = railStatus,
                            label = "Unread",
                            dashed = dashedRail,
                            differentiateWithoutColor = false,
                            modifier = Modifier
                                .align(Alignment.CenterStart)
                                .fillMaxHeight(),
                        )
                    }
                }
            }

            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(
                        start = if (differentiateWithoutColor) 21.dp else 15.dp,
                        end = Tokens.Space.m + Tokens.Icon.sm + Tokens.Space.s,
                        top = 10.dp,
                        bottom = 10.dp,
                    ),
                verticalArrangement = Arrangement.spacedBy(2.dp),
                content = content,
            )
            // The same trailing space for both states keeps the text edges aligned.
            Box(
                modifier = Modifier.align(Alignment.CenterEnd).padding(end = Tokens.Space.m).size(Tokens.Icon.sm),
                contentAlignment = Alignment.Center,
            ) {
                Icon(
                    imageVector = Icons.Rounded.ChevronRight,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.65f),
                )
            }
        }
    }
}

/**
 * Compact chat row without a leading LLM logo: slim leading unread rail,
 * trailing chevron, title + timestamp, full-width preview, and a footer
 * ending in [StatusLine]. Grouping by workspace hides only its name. A
 * chat that waits for a sign-in, or whose agent can be restarted, has the
 * button for it: signing in is done in the chat, and [onRestart] restarts.
 */
@Composable
fun ChatAgentRow(
    item: ChatItem,
    titleLines: Int,
    detailLines: Int,
    showsComputer: Boolean = true,
    showsWorkspace: Boolean = true,
    showsPullRequest: Boolean = true,
    onClick: () -> Unit,
    onToggleFavorite: (() -> Unit)? = null,
    onManageLabels: (() -> Unit)? = null,
    onFilterLabel: ((String) -> Unit)? = null,
    onSummarize: (() -> Unit)? = null,
    onCopyLink: (() -> Unit)? = null,
    onSelect: (() -> Unit)? = null,
    onToggleRead: (() -> Unit)? = null,
    onOpenWorkspace: (() -> Unit)? = null,
    /** Restarts the agent; returns why it could not, or null. */
    onRestart: (suspend () -> String?)? = null,
    shape: Shape = MaterialTheme.shapes.medium,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
    modifier: Modifier = Modifier,
    /** Applied to the clickable card itself, which TalkBack reads as the row. */
    cardModifier: Modifier = Modifier,
    offline: Boolean = false,
) {
    var menuOpen by remember(item.key, item.chat.summary?.threadId, item.chat.summary?.epoch) { mutableStateOf(false) }
    val hasMenu = onCopyLink != null || onSelect != null || onManageLabels != null || onToggleFavorite != null ||
        onSummarize != null || onToggleRead != null || (showsWorkspace && onOpenWorkspace != null)
    // Only the line's words follow the clock, and it reads that itself.
    val status = remember(item.chat) { ChatRowStatus.of(item.chat, System.currentTimeMillis()) }
    val role = item.chat.summary?.role
    val detail = RowText.chatDetail(item)
    val detailIcon = when (detail.kind) {
        ChatDetailKind.SUMMARY -> Icons.Rounded.AutoAwesome
        ChatDetailKind.SUMMARY_FAILED -> Icons.Rounded.Warning
        ChatDetailKind.PLAIN -> null
    }
    val previewColor = if (item.unread) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant

    Box(modifier = modifier.fillMaxWidth()) {
        AgentRowCard(
            unread = item.unread,
            status = status.rail ?: Home.AgentStatus.IDLE,
            dashedRail = status.dashedRail,
            onClick = onClick,
            onLongClick = if (hasMenu) ({ menuOpen = true }) else null,
            shape = shape,
            containerColor = containerColor,
            modifier = cardModifier,
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.Top,
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                role?.let { RoleBadge(it, size = Tokens.Size.agentIconSmall) }
                Text(
                    text = rememberRowMarkdown(RowText.title(item)),
                    style = MaterialTheme.typography.titleSmall.copy(
                        fontWeight = if (item.unread) FontWeight.SemiBold else FontWeight.Medium,
                    ),
                    maxLines = titleLines,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (!status.tellsTime && status.state != ChatRowState.WORKING) {
                    val time = relativeTimeLabel(item.lastActivityMs)
                    if (time.isNotEmpty()) {
                        Text(
                            text = time,
                            modifier = Modifier.padding(top = Tokens.Space.xxs),
                            style = MaterialTheme.typography.labelSmall.copy(
                                fontWeight = if (item.unread) FontWeight.SemiBold else FontWeight.Normal,
                                fontFeatureSettings = "tnum",
                            ),
                            color = if (item.unread) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                        )
                    }
                }
            }

            RowText.update(item)?.let { update ->
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xs),
                ) {
                    Icon(update.icon, contentDescription = null, tint = update.color, modifier = Modifier.size(Tokens.Icon.xs))
                    Text(
                        text = update.text,
                        style = MaterialTheme.typography.bodySmall,
                        color = if (update.failed) update.color else MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            IconPrefixedPreview(
                icon = detailIcon,
                text = detail.text,
                color = previewColor,
                maxLines = detailLines,
                markdown = true,
                lead = role?.let { it.name to it.ink },
            )

            AgentRowFooter(
                computerName = item.computer.name,
                workspace = item.workspace,
                onManageLabels = onManageLabels,
                onFilterLabel = onFilterLabel,
                tags = item.workspace.rowLabels(item.chat.labels),
                showsComputer = showsComputer,
                offline = offline,
                showsWorkspace = showsWorkspace,
                showsPullRequest = showsPullRequest,
            ) {
                val waitsOn = item.waitsOn
                if (waitsOn > 0) StatusLine(item.chat) { _, _ -> ChatRowStatus.waiting(waitsOn) }
                else StatusLine(item.chat, reserveClockWidth = showsComputer || offline)
            }

            val below = Modifier.padding(top = Tokens.Space.s)
            when {
                status.state == ChatRowState.SIGN_IN -> SheprdButton("Sign in", onClick = onClick, modifier = below, role = ButtonRole.SECONDARY)
                status.restarts && onRestart != null -> key(item.id) { RestartButton(onRestart, below) }
            }
        }

        if (hasMenu) {
            ChatRowMenu(
                item, menuOpen, { menuOpen = false }, onManageLabels, onToggleFavorite,
                onSelect, onSummarize, onToggleRead, if (showsWorkspace) onOpenWorkspace else null, onCopyLink,
            )
        }
    }
}

@Composable
internal fun ChatRowMenu(
    item: ChatItem,
    expanded: Boolean,
    dismiss: () -> Unit,
    onManageLabels: (() -> Unit)? = null,
    onToggleFavorite: (() -> Unit)? = null,
    onSelect: (() -> Unit)? = null,
    onSummarize: (() -> Unit)? = null,
    onToggleRead: (() -> Unit)? = null,
    onOpenWorkspace: (() -> Unit)? = null,
    onCopyLink: (() -> Unit)? = null,
) {
    DropdownMenu(expanded = expanded, onDismissRequest = dismiss) {
        if (onManageLabels != null) {
            ManageLabelsItem { dismiss(); onManageLabels() }
        }
        if (onToggleFavorite != null) {
            DropdownMenuItem(
                text = { Text(if (item.favorite) "Remove from Favorites" else "Add to Favorites") },
                leadingIcon = {
                    Icon(
                        if (item.favorite) Icons.Rounded.Star else Icons.Rounded.StarOutline,
                        contentDescription = null,
                        tint = if (item.favorite) SheprdColors.PrWaiting else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                },
                onClick = {
                    dismiss()
                    onToggleFavorite()
                },
            )
        }
        if (onSelect != null) {
            DropdownMenuItem(text = { Text("Select") }, onClick = {
                dismiss()
                onSelect()
            })
        }
        if (onCopyLink != null) {
            DropdownMenuItem(
                text = { Text("Copy chat link") },
                leadingIcon = { Icon(Icons.Rounded.Link, contentDescription = null) },
                onClick = { dismiss(); onCopyLink() },
            )
        }
        if (onSummarize != null) {
            DropdownMenuItem(
                text = { Text("Summarize") },
                leadingIcon = { Icon(Icons.Rounded.AutoAwesome, contentDescription = null) },
                onClick = {
                    dismiss()
                    onSummarize()
                },
            )
        }
        if (onToggleRead != null) {
            DropdownMenuItem(
                text = { Text(if (item.unread) "Mark as Read" else "Mark as Unread") },
                leadingIcon = {
                    Icon(
                        if (item.unread) Icons.Rounded.MarkChatRead else Icons.Rounded.MarkChatUnread,
                        contentDescription = null,
                    )
                },
                onClick = {
                    dismiss()
                    onToggleRead()
                },
            )
        }
        if (onOpenWorkspace != null) {
            DropdownMenuItem(
                text = { Text("Open workspace") },
                leadingIcon = { Icon(Icons.Rounded.Layers, contentDescription = null) },
                onClick = {
                    dismiss()
                    onOpenWorkspace()
                },
            )
        }
    }
}

/**
 * Compact terminal-agent row without a leading LLM logo: slim leading status
 * rail, trailing chevron, terminal-prefixed full-width preview, and a footer
 * with the host opposite the status or timestamp.
 */
@Composable
fun TerminalAgentRow(
    item: TerminalItem,
    titleLines: Int,
    detailLines: Int,
    showsComputer: Boolean = true,
    showsWorkspace: Boolean = true,
    showsPullRequest: Boolean = true,
    onClick: () -> Unit,
    onToggleFavorite: (() -> Unit)? = null,
    onManageLabels: (() -> Unit)? = null,
    onFilterLabel: ((String) -> Unit)? = null,
    onOpenWorkspace: (() -> Unit)? = null,
    shape: Shape = MaterialTheme.shapes.medium,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
    modifier: Modifier = Modifier,
    /** Applied to the clickable card itself, which TalkBack reads as the row. */
    cardModifier: Modifier = Modifier,
    offline: Boolean = false,
) {
    var menuOpen by remember { mutableStateOf(false) }
    val hasMenu = onManageLabels != null || onToggleFavorite != null || (showsWorkspace && onOpenWorkspace != null)
    val preview = RowText.terminalPreview(item, showsWorkspace = showsWorkspace)
    val previewColor = if (item.unread) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant

    Box(modifier = modifier.fillMaxWidth()) {
        AgentRowCard(
            unread = item.unread,
            status = item.agent?.status ?: Home.AgentStatus.UNKNOWN,
            onClick = onClick,
            onLongClick = if (hasMenu) ({ menuOpen = true }) else null,
            shape = shape,
            containerColor = containerColor,
            modifier = cardModifier,
        ) {
            Text(
                text = item.title,
                style = MaterialTheme.typography.titleSmall.copy(
                    fontWeight = if (item.unread) FontWeight.SemiBold else FontWeight.Medium,
                ),
                maxLines = titleLines,
                overflow = TextOverflow.Ellipsis,
            )

            IconPrefixedPreview(
                icon = Icons.Rounded.Terminal,
                text = preview,
                color = previewColor,
                maxLines = detailLines,
                spokenPrefix = "Terminal",
            )

            val status = item.agent?.status?.takeIf { item.needsYou || item.working }
            val label = status?.label ?: relativeTimeLabel(item.changedMs)
            AgentRowFooter(
                computerName = item.computer.name,
                workspace = item.workspace,
                onManageLabels = onManageLabels,
                onFilterLabel = onFilterLabel,
                tags = item.workspace.rowLabels(item.agent?.labels),
                showsComputer = showsComputer,
                offline = offline,
                showsWorkspace = showsWorkspace,
                showsPullRequest = showsPullRequest,
                status = if (label.isEmpty()) null else ({
                    Text(
                        text = label,
                        style = MaterialTheme.typography.labelSmall.copy(fontFeatureSettings = "tnum"),
                        fontWeight = when {
                            status != null -> FontWeight.Medium
                            item.unread -> FontWeight.SemiBold
                            else -> FontWeight.Normal
                        },
                        color = when {
                            status != null -> status.ink().current
                            item.unread -> MaterialTheme.colorScheme.primary
                            else -> MaterialTheme.colorScheme.onSurfaceVariant
                        },
                        maxLines = 1,
                    )
                }),
            )
        }

        if (hasMenu) {
            DropdownMenu(expanded = menuOpen, onDismissRequest = { menuOpen = false }) {
                if (onManageLabels != null) {
                    ManageLabelsItem { menuOpen = false; onManageLabels() }
                }
                if (onToggleFavorite != null) {
                    DropdownMenuItem(
                        text = { Text(if (item.favorite) "Remove from Favorites" else "Add to Favorites") },
                        leadingIcon = {
                            Icon(
                                if (item.favorite) Icons.Rounded.Star else Icons.Rounded.StarOutline,
                                contentDescription = null,
                                tint = if (item.favorite) SheprdColors.PrWaiting else MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        },
                        onClick = {
                            menuOpen = false
                            onToggleFavorite()
                        },
                    )
                }
                if (showsWorkspace && onOpenWorkspace != null) {
                    DropdownMenuItem(
                        text = { Text("Open workspace") },
                        leadingIcon = { Icon(Icons.Rounded.Layers, contentDescription = null) },
                        onClick = {
                            menuOpen = false
                            onOpenWorkspace()
                        },
                    )
                }
            }
        }
    }
}

@Composable
internal fun AgentTags(names: List<String>, filter: ((String) -> Unit)?, manage: (() -> Unit)?) {
    names.forEach { name ->
        val modifier = if (filter == null) Modifier else Modifier.combinedClickable(
            onClickLabel = "Filter by $name",
            onClick = { filter(name) },
            onLongClickLabel = "Manage labels",
            onLongClick = manage,
        )
        TagPill(name, modifier)
    }
}

@Composable
internal fun ManageLabelsItem(onClick: () -> Unit) {
    DropdownMenuItem(
        text = { Text("Manage labels") },
        leadingIcon = { Icon(Icons.AutoMirrored.Rounded.Label, contentDescription = null) },
        onClick = onClick,
    )
}
