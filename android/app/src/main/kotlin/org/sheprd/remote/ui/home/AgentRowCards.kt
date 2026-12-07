package org.sheprd.remote.ui.home

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.MarkChatRead
import androidx.compose.material.icons.filled.MarkChatUnread
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarOutline
import androidx.compose.material.icons.filled.Terminal
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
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
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.sheprd.model.AgentMessage
import org.sheprd.model.AgentSort
import org.sheprd.model.ChatItem
import org.sheprd.model.Home
import org.sheprd.model.TerminalItem
import org.sheprd.remote.ui.components.AgentBadgeIcon
import org.sheprd.remote.ui.components.PlaceLabel
import org.sheprd.remote.ui.components.PullRequestPill
import org.sheprd.remote.ui.components.TagPill
import org.sheprd.remote.ui.components.UnopenedPrPill
import org.sheprd.remote.ui.components.relativeTimeLabel
import org.sheprd.remote.ui.theme.SheprdColors

internal enum class GroupRowPosition {
    SINGLE,
    FIRST,
    MIDDLE,
    LAST,
}

private val GroupCardSingleShape = RoundedCornerShape(20.dp)
private val GroupCardTopShape = RoundedCornerShape(topStart = 20.dp, topEnd = 20.dp, bottomStart = 4.dp, bottomEnd = 4.dp)
private val GroupCardMiddleShape = RoundedCornerShape(4.dp)
private val GroupCardBottomShape = RoundedCornerShape(topStart = 4.dp, topEnd = 4.dp, bottomStart = 20.dp, bottomEnd = 20.dp)

private fun groupRowShape(position: GroupRowPosition): Shape = when (position) {
    GroupRowPosition.SINGLE -> GroupCardSingleShape
    GroupRowPosition.FIRST -> GroupCardTopShape
    GroupRowPosition.MIDDLE -> GroupCardMiddleShape
    GroupRowPosition.LAST -> GroupCardBottomShape
}

private val BUILTIN_SECTION_IDS = setOf("starred", "needs_you", "working", "idle")

@Composable
internal fun AgentSectionHeader(
    section: AgentSort.Section,
    folded: Boolean,
    isFirst: Boolean,
    onToggle: () -> Unit,
) {
    val isWorkspaceGroup = section.id !in BUILTIN_SECTION_IDS && " · " in section.title
    Row(
        modifier = Modifier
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
                color = if (section.id == "needs_you") SheprdColors.StatusBlocked else MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
        }
        Text(
            text = section.items.size.toString(),
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun ChatListCard(
    item: ChatItem,
    showsPlace: Boolean,
    position: GroupRowPosition,
    titleLines: Int,
    detailLines: Int,
    onClick: () -> Unit,
    onToggleFavorite: () -> Unit,
    onToggleRead: () -> Unit,
    onSummarize: () -> Unit,
    onOpenWorkspace: () -> Unit,
) {
    var showMenu by remember { mutableStateOf(false) }

    val title = remember(item.chat.title, item.chat.summary?.firstPrompt, item.chat.agent) {
        item.chat.title.trim().ifEmpty {
            item.chat.summary?.firstPrompt?.trim().orEmpty().ifEmpty { item.chat.agent ?: "New chat" }
        }
    }
    val detailText = remember(item.chat.summary?.rowSummary, item.chat.summary?.lastText, item.working) {
        when (val rs = item.chat.summary?.rowSummary) {
            is Home.RowSummary.Ready -> "✨ ${plainPreviewText(rs.text)}"
            is Home.RowSummary.Pending -> "✨ Summarizing…"
            is Home.RowSummary.Failed -> "⚠ ${rs.reason}"
            else -> item.chat.summary?.lastText?.let { plainPreviewText(AgentMessage.rowLine(it)) }?.takeIf { it.isNotBlank() }
                ?: if (item.working) "Working…" else "No messages yet"
        }
    }
    val labels = remember(item.workspace.labels, item.chat.labels) {
        item.workspace.rowLabels(item.chat.labels)
    }
    val time = remember(item.lastActivityMs) { relativeTimeLabel(item.lastActivityMs) }
    val hasPrBadge = item.workspace.pullRequest != null || (item.workspace.unopenedCommits ?: 0) > 0
    val showMetaRow = showsPlace || hasPrBadge
    val cardBg = MaterialTheme.colorScheme.surfaceContainer
    val hasNextInGroup = position == GroupRowPosition.FIRST || position == GroupRowPosition.MIDDLE

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .padding(bottom = if (hasNextInGroup) 2.dp else 0.dp)
            .clip(groupRowShape(position))
            .background(cardBg),
    ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .combinedClickable(
                        onClick = onClick,
                        onLongClick = { showMenu = true },
                    )
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.Top,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Box(modifier = Modifier.padding(top = 2.dp)) {
                    AgentBadgeIcon(agent = item.chat.agent, status = item.chat.status, asking = item.needsYou)
                    if (item.unread) {
                        Box(
                            modifier = Modifier
                                .align(Alignment.TopStart)
                                .size(8.dp)
                                .clip(CircleShape)
                                .background(MaterialTheme.colorScheme.primary),
                        )
                    }
                }

                Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    // Row 1: Chat title + relative timestamp (aligned to first line baseline, matching iOS)
                    Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(
                            text = title,
                            style = MaterialTheme.typography.titleSmall.copy(
                                fontWeight = if (item.unread) FontWeight.Bold else FontWeight.SemiBold,
                            ),
                            maxLines = titleLines,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.weight(1f).alignByBaseline(),
                        )
                        if (time.isNotEmpty()) {
                            Text(
                                text = time,
                                style = MaterialTheme.typography.labelSmall,
                                color = if (item.unread) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                                maxLines = 1,
                                modifier = Modifier.alignByBaseline(),
                            )
                        }
                    }

                    // Row 2: Distinct location metadata (italic host · medium workspace) + PR badge
                    if (showMetaRow) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            if (showsPlace) {
                                PlaceLabel(
                                    computerName = item.computer.name,
                                    workspaceLabel = item.workspace.label,
                                    workspaceMerged = item.workspace.merged,
                                    style = MaterialTheme.typography.labelMedium,
                                    modifier = Modifier.weight(1f),
                                )
                            } else {
                                Box(Modifier.weight(1f))
                            }
                            item.workspace.pullRequest?.let { PullRequestPill(it) }
                                ?: item.workspace.unopenedCommits?.takeIf { it > 0 }?.let { UnopenedPrPill(it) }
                        }
                    }

                    // Row 3: Full-width message preview
                    Text(
                        text = detailText,
                        style = MaterialTheme.typography.bodySmall.copy(lineHeight = 18.sp),
                        color = if (item.unread) {
                            MaterialTheme.colorScheme.onSurface.copy(alpha = 0.88f)
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                        maxLines = detailLines,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.fillMaxWidth(),
                    )

                    if (labels.isNotEmpty()) {
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.padding(top = 2.dp),
                        ) {
                            labels.take(3).forEach { TagPill(it) }
                        }
                    }
                }
            }

            DropdownMenu(expanded = showMenu, onDismissRequest = { showMenu = false }) {
                DropdownMenuItem(
                    text = { Text(if (item.favorite) "Unstar" else "Star") },
                    leadingIcon = { Icon(if (item.favorite) Icons.Default.Star else Icons.Default.StarOutline, contentDescription = null) },
                    onClick = { showMenu = false; onToggleFavorite() },
                )
                DropdownMenuItem(
                    text = { Text("Summarize") },
                    leadingIcon = { Icon(Icons.Default.AutoAwesome, contentDescription = null) },
                    onClick = { showMenu = false; onSummarize() },
                )
                DropdownMenuItem(
                    text = { Text(if (item.unread) "Mark as Read" else "Mark as Unread") },
                    leadingIcon = { Icon(if (item.unread) Icons.Default.MarkChatRead else Icons.Default.MarkChatUnread, contentDescription = null) },
                    onClick = { showMenu = false; onToggleRead() },
                )
                DropdownMenuItem(
                    text = { Text("Open Workspace") },
                    leadingIcon = { Icon(Icons.Default.Folder, contentDescription = null) },
                    onClick = { showMenu = false; onOpenWorkspace() },
                )
            }
        }
}

@Composable
internal fun AgentTerminalCard(
    item: TerminalItem,
    showsPlace: Boolean,
    position: GroupRowPosition,
    titleLines: Int,
    detailLines: Int,
    onClick: () -> Unit,
) {
    val time = remember(item.changedMs) { relativeTimeLabel(item.changedMs) }
    val preview = remember(item.agent?.preview) {
        item.agent?.preview?.trim().orEmpty().ifEmpty { "Terminal" }
    }
    val hasPrBadge = item.workspace.pullRequest != null || (item.workspace.unopenedCommits ?: 0) > 0
    val showMetaRow = showsPlace || hasPrBadge
    val hasNextInGroup = position == GroupRowPosition.FIRST || position == GroupRowPosition.MIDDLE

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .padding(bottom = if (hasNextInGroup) 2.dp else 0.dp)
            .clip(groupRowShape(position))
            .background(MaterialTheme.colorScheme.surfaceContainer),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clickable(onClick = onClick)
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.Top,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Box(modifier = Modifier.padding(top = 2.dp)) {
                AgentBadgeIcon(agent = item.agent?.name, status = item.agent?.status ?: Home.AgentStatus.UNKNOWN)
            }
            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        item.title,
                        style = MaterialTheme.typography.titleSmall.copy(
                            fontWeight = if (item.unread) FontWeight.Bold else FontWeight.SemiBold,
                        ),
                        maxLines = titleLines,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f).alignByBaseline(),
                    )
                    if (time.isNotEmpty()) {
                        Text(
                            text = time,
                            style = MaterialTheme.typography.labelSmall,
                            color = if (item.unread) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            modifier = Modifier.alignByBaseline(),
                        )
                    }
                }

                if (showMetaRow) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        if (showsPlace) {
                            PlaceLabel(
                                computerName = item.computer.name,
                                workspaceLabel = item.workspace.label,
                                workspaceMerged = item.workspace.merged,
                                style = MaterialTheme.typography.labelMedium,
                                modifier = Modifier.weight(1f),
                            )
                        } else {
                            Box(Modifier.weight(1f))
                        }
                        item.workspace.pullRequest?.let { PullRequestPill(it) }
                            ?: item.workspace.unopenedCommits?.takeIf { it > 0 }?.let { UnopenedPrPill(it) }
                    }
                }

                Row(
                    verticalAlignment = Alignment.Top,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(
                        Icons.Default.Terminal,
                        contentDescription = null,
                        modifier = Modifier.padding(top = 2.dp).size(14.dp),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Text(
                        preview,
                        style = MaterialTheme.typography.bodySmall.copy(lineHeight = 18.sp),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = detailLines,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }
    }
}

private val MD_LINK_REGEX = Regex("""\[([^\]]+)]\(([^)]+)\)""")
private val MD_STYLE_REGEX = Regex("""(\*\*|__|~~|`)""")
private val MD_HEADING_REGEX = Regex("""(?m)^\s*#{1,6}\s+""")
private val MD_WHITESPACE_REGEX = Regex("""\s+""")

private fun plainPreviewText(raw: String): String =
    raw
        .replace(MD_LINK_REGEX, "$1")
        .replace(MD_HEADING_REGEX, "")
        .replace(MD_STYLE_REGEX, "")
        .replace(MD_WHITESPACE_REGEX, " ")
        .trim()
