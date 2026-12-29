package org.sheprd.remote.ui.design

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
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
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.PathMeasure
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.ChatItem
import org.sheprd.model.ChatRowStatus
import org.sheprd.model.RowText
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.components.MachineStatusBadge
import org.sheprd.remote.ui.components.rememberRowMarkdown
import kotlin.math.roundToInt

/** Where the connector drops from the caller's row, under the start of its text. */
private val ConnectorStart = 20.dp
private val ConnectorWidth = 11.dp
private val ConnectorRadius = 7.dp

/** Of the row's width, the most a status takes from the title. */
private const val STATUS_SHARE = 0.6f

/**
 * An agent another chat's agent runs, as a line under that chat's row: it is
 * the caller's to look after, so it says only what it does and how it goes.
 * With [arrives], the connector draws itself in and the words follow, for an
 * agent that was just started. A tap still opens the chat.
 */
@Composable
fun WorkerRow(
    item: ChatItem,
    callerTitle: String,
    /** Another line follows, so the connector runs on. */
    continues: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    onLongClick: (() -> Unit)? = null,
    arrives: Boolean = false,
    offline: Boolean = false,
    shape: Shape = MaterialTheme.shapes.medium,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
) {
    NestedLine(continues, onClick, modifier.semantics { stateDescription = "Managed by $callerTitle" }, onLongClick, arrives, shape, containerColor) {
        Text(
            text = rememberRowMarkdown(RowText.title(item)),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.78f),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
        if (offline) MachineStatusBadge(MachineLinkState.OFFLINE)
        StatusLine(item.chat, Modifier.atMost(STATUS_SHARE), read = ChatRowStatus::worker)
    }
}

/** The line that shows the workers folded past the first few, or hides them again. */
@Composable
fun WorkerFoldRow(
    hidden: Int,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    shape: Shape = MaterialTheme.shapes.medium,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainerLow,
) {
    NestedLine(false, onClick, modifier, null, false, shape, containerColor) {
        Text(
            text = if (hidden > 0) "$hidden more" else "Show fewer",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.semantics { contentDescription = if (hidden > 0) "Show $hidden more agents" else "Show fewer agents" },
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun NestedLine(
    continues: Boolean,
    onClick: () -> Unit,
    modifier: Modifier,
    onLongClick: (() -> Unit)?,
    arrives: Boolean,
    shape: Shape,
    containerColor: Color,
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
                .drawBehind { connector(line, continues, progress.value) }
                .heightIn(min = Tokens.Size.tapTargetAndroid)
                .padding(
                    start = ConnectorStart + ConnectorWidth + Tokens.Space.s,
                    end = Tokens.Space.m + Tokens.Icon.sm + Tokens.Space.s,
                )
                .graphicsLayer {
                    alpha = progress.value
                    translationY = (progress.value - 1f) * Tokens.Space.l.toPx()
                },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
            content = content,
        )
    }
}

/** No wider than [share] of the room there is. */
private fun Modifier.atMost(share: Float) = layout { measurable, constraints ->
    val placeable = measurable.measure(constraints.copy(maxWidth = (constraints.maxWidth * share).roundToInt()))
    layout(placeable.width, placeable.height) { placeable.placeRelative(0, 0) }
}

/** Down from the caller and round to the title, [progress] of the way; and on down when another line follows. */
private fun DrawScope.connector(color: Color, continues: Boolean, progress: Float) {
    val x = ConnectorStart.toPx()
    val middle = size.height / 2f
    val radius = ConnectorRadius.toPx()
    val stroke = Stroke(width = 1.5.dp.toPx(), cap = StrokeCap.Round)
    val elbow = Path().apply {
        moveTo(x, 0f)
        lineTo(x, middle - radius)
        quadraticTo(x, middle, x + radius, middle)
        lineTo(x + ConnectorWidth.toPx(), middle)
    }
    if (progress < 1f) {
        val measure = PathMeasure().apply { setPath(elbow, false) }
        val drawn = Path()
        measure.getSegment(0f, measure.length * progress, drawn, true)
        drawPath(drawn, color, style = stroke)
    } else {
        drawPath(elbow, color, style = stroke)
    }
    if (continues) {
        val from = middle - radius
        drawLine(color, Offset(x, from), Offset(x, from + (size.height - from) * progress), stroke.width)
    }
}
