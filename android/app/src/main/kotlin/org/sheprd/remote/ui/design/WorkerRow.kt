package org.sheprd.remote.ui.design

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import org.sheprd.model.ChatItem
import org.sheprd.model.ChatRowState
import org.sheprd.model.ChatRowStatus
import org.sheprd.model.RowText
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.components.MachineStatusBadge
import org.sheprd.remote.ui.components.rememberRowMarkdown

/** A status mark on the left leaves the full remaining line for the title. */
@Composable
fun WorkerRow(
    item: ChatItem,
    callerTitle: String,
    first: Boolean,
    continues: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    onLongClick: (() -> Unit)? = null,
    arrives: Boolean = false,
    offline: Boolean = false,
    shape: Shape = MaterialTheme.shapes.medium,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
) {
    val state = remember(item.chat) { ChatRowStatus.worker(item.chat, 0L).state }
    val spoken = modifier.semantics { stateDescription = "Managed by $callerTitle" }
    NestedLine(first, continues, onClick, spoken, onLongClick, arrives, shape, containerColor, divider = first && state != ChatRowState.REPORTED) {
        StatusGlyph(state, Modifier.size(Tokens.Icon.sm), differentiateWithoutColor = true)
        Text(
            text = rememberRowMarkdown(RowText.title(item)),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurface,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (offline) MachineStatusBadge(MachineLinkState.OFFLINE)
    }
}

/** The disclosure stays above the reports. Only its time ticks. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun WorkerFoldRow(
    count: Int,
    latest: ChatItem,
    expanded: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    shape: Shape = MaterialTheme.shapes.medium,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
) {
    val spoken = modifier.semantics { stateDescription = if (expanded) "Expanded" else "Collapsed" }
    NestedLine(true, false, onClick, spoken, null, false, shape, containerColor, divider = true) {
        if (!expanded) StatusGlyph(ChatRowState.REPORTED, Modifier.size(Tokens.Icon.sm).clearAndSetSemantics {})
        FlowRow(Modifier.weight(1f), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(
                text = if (count == 1) "1 subagent" else "$count subagents",
                style = MaterialTheme.typography.titleSmall,
                modifier = Modifier.padding(end = Tokens.Space.m),
            )
            StatusLine(latest.chat, showGlyph = false, read = ChatRowStatus::worker)
        }
        Icon(
            Icons.Rounded.ExpandMore,
            contentDescription = null,
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(Tokens.Icon.md).rotate(if (expanded) 180f else 0f),
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun NestedLine(
    first: Boolean,
    continues: Boolean,
    onClick: () -> Unit,
    modifier: Modifier,
    onLongClick: (() -> Unit)?,
    arrives: Boolean,
    shape: Shape,
    containerColor: Color,
    divider: Boolean,
    content: @Composable RowScope.() -> Unit,
) {
    // Saved, so a line that scrolled away and back does not arrive again.
    var arrived by rememberSaveable { mutableStateOf(!arrives) }
    val still = rememberReduceMotion()
    val progress = remember { Animatable(if (arrived || still) 1f else 0f) }
    LaunchedEffect(Unit) {
        arrived = true
        progress.animateTo(1f, tween(Tokens.Motion.arriveMillis, easing = Tokens.Easing.enter))
    }
    val line = MaterialTheme.colorScheme.outlineVariant
    Surface(color = containerColor, shape = shape, modifier = modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier
                .clip(shape)
                .combinedClickable(onClick = onClick, onLongClick = onLongClick)
                .heightIn(min = Tokens.Size.tapTargetAndroid)
                .padding(start = Tokens.Space.xxl, end = Tokens.Space.xl)
                .drawBehind {
                    if (divider) drawLine(line, Offset.Zero, Offset(size.width, 0f), 1.dp.toPx())
                    val radius = Tokens.Icon.sm.toPx() / 2
                    val x = if (layoutDirection == LayoutDirection.Ltr) radius else size.width - radius
                    val gap = radius + Tokens.Space.xs.toPx()
                    val length = (center.y - gap) * progress.value
                    if (!first) drawLine(line, Offset(x, 0f), Offset(x, length), 1.dp.toPx())
                    if (continues) drawLine(line, Offset(x, center.y + gap), Offset(x, center.y + gap + length), 1.dp.toPx())
                }
                .graphicsLayer {
                    alpha = progress.value
                    translationY = (progress.value - 1f) * Tokens.Space.l.toPx()
                },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
            content = content,
        )
    }
}
