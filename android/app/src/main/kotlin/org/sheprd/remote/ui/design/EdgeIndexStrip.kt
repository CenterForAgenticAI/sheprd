package org.sheprd.remote.ui.design

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.view.HapticFeedbackConstantsCompat
import androidx.core.view.ViewCompat
import kotlin.math.abs
import org.sheprd.model.EdgeIndex
import org.sheprd.model.Home

/** What the bubble beside a touched mark says: its [section], then the row's [title]. */
data class EdgeIndexLabel(val section: String, val title: String, val status: Home.AgentStatus?)

private val LetterHeight = 16.dp
private val DotHeight = 9.dp
private val DotSize = 5.dp
private val TouchedDotSize = 8.dp

/** The marks, inside the list's 16 dp margin. */
private val MarksWidth = 18.dp

/** Wider than the marks for a thumb, but short of 48 dp so a row's own edge still opens it. */
private val TouchWidth = 24.dp

/** How long a still finger waits before the list moves, so a back swipe from the edge does not scroll it. */
private const val HOLD_MS = 100L

/**
 * The index on a long list's trailing edge: each section's letter, then a dot
 * per row in its status's color. A tap or a drag along it calls [onJump] with
 * the touched header's or row's id, and a bubble with its [label] says where
 * that is.
 *
 * TalkBack moves by the section headers instead, so the strip is hidden from
 * it. [held] shows a mark as touched, for the catalog.
 */
@Composable
fun EdgeIndexStrip(
    parts: List<EdgeIndex.Part>,
    label: (String) -> EdgeIndexLabel?,
    onJump: (String) -> Unit,
    modifier: Modifier = Modifier,
    haptics: Boolean = true,
    held: String? = null,
) {
    val density = LocalDensity.current
    val view = LocalView.current
    val metrics = remember(density) { with(density) { EdgeIndex.Metrics(LetterHeight.toPx(), DotHeight.toPx()) } }
    var touched by remember { mutableStateOf<String?>(null) }

    BoxWithConstraints(modifier.fillMaxHeight().clearAndSetSemantics {}, contentAlignment = Alignment.CenterEnd) {
        val height = constraints.maxHeight.toFloat()
        val entries = remember(parts, height, metrics) { EdgeIndex.fitting(parts, height, metrics) }
        if (entries.isEmpty()) return@BoxWithConstraints
        val total = metrics.total(entries)
        val shown = touched ?: held

        val currentEntries by rememberUpdatedState(entries)
        val jump by rememberUpdatedState(onJump)
        val ticks by rememberUpdatedState(haptics)
        Box(
            Modifier
                .width(TouchWidth)
                .height(with(density) { total.toDp() })
                .pointerInput(metrics) {
                    awaitEachGesture {
                        val down = awaitFirstDown()
                        down.consume()
                        var jumped: String? = null

                        // The bubble answers the touch at once; the list follows once the gesture is the strip's.
                        fun touch(y: Float, move: Boolean) {
                            val target = EdgeIndex.at(currentEntries, y, metrics)?.target ?: return
                            touched = target
                            if (!move || target == jumped) return
                            jumped = target
                            if (ticks) ViewCompat.performHapticFeedback(view, HapticFeedbackConstantsCompat.SEGMENT_FREQUENT_TICK)
                            jump(target)
                        }
                        try {
                            touch(down.position.y, move = false)
                            val claim = awaitClaim(down)
                            if (claim is Claim.Lost) return@awaitEachGesture
                            touch((claim as? Claim.At)?.y ?: down.position.y, move = true)
                            if (claim is Claim.At && claim.lifted) return@awaitEachGesture
                            while (true) {
                                val change = next(down) ?: break
                                if (!change.pressed) break
                                change.consume()
                                touch(change.position.y, move = true)
                            }
                        } finally {
                            touched = null
                        }
                    }
                },
            contentAlignment = Alignment.CenterEnd,
        ) {
            Marks(entries, metrics, shown)
        }

        val at = entries.indexOfFirst { it.target == shown }
        val text = shown?.let(label)
        if (at >= 0 && text != null) {
            val center = (height - total) / 2 + metrics.total(entries.take(at)) + metrics.height(entries[at]) / 2
            Bubble(
                text,
                Modifier
                    .align(Alignment.TopEnd)
                    .padding(end = TouchWidth + Tokens.Space.xs)
                    // Its low corner points at the mark, and it never leaves the list.
                    .layout { measurable, limits ->
                        val bubble = measurable.measure(limits.copy(minWidth = 0, minHeight = 0))
                        val y = (center - bubble.height).toInt().coerceIn(0, (limits.maxHeight - bubble.height).coerceAtLeast(0))
                        layout(bubble.width, limits.maxHeight) { bubble.place(0, y) }
                    },
            )
        }
    }
}

/** Who a touch on the strip belongs to. */
private sealed interface Claim {
    /** The strip's, at [y]; [lifted] when it was a tap. */
    data class At(val y: Float, val lifted: Boolean) : Claim

    /** The system's, such as a back swipe, or a sideways drag that means nothing here. */
    data object Lost : Claim
}

/** Waits for a tap, a vertical drag, or a still finger (null); a sideways or canceled gesture is lost. */
private suspend fun AwaitPointerEventScope.awaitClaim(down: PointerInputChange): Claim? = withTimeoutOrNull(HOLD_MS) {
    var claim: Claim? = null
    while (claim == null) {
        val change = next(down)
        val moved = change?.let { it.position - down.position } ?: Offset.Zero
        claim = when {
            // The system taking the gesture arrives as a consumed lift.
            change == null || change.isConsumed -> Claim.Lost
            !change.pressed -> Claim.At(change.position.y, lifted = true)
            abs(moved.x) > viewConfiguration.touchSlop / 2 && abs(moved.x) > abs(moved.y) -> Claim.Lost
            abs(moved.y) > viewConfiguration.touchSlop / 2 -> Claim.At(change.position.y, lifted = false)
            else -> null
        }
        change?.consume()
    }
    claim
}

/** The next change of the finger that went [down]. */
private suspend fun AwaitPointerEventScope.next(down: PointerInputChange): PointerInputChange? =
    awaitPointerEvent().changes.firstOrNull { it.id == down.id }

/** The letters and dots, drawn rather than composed: there can be a hundred, and they redraw as the finger moves. */
@Composable
private fun Marks(entries: List<EdgeIndex.Entry>, metrics: EdgeIndex.Metrics, touched: String?) {
    val measurer = rememberTextMeasurer()
    val dark = LocalIsDarkTheme.current
    // A fixed size: the strip is a picture of the list, and the bubble carries the readable text.
    val letterStyle = with(LocalDensity.current) {
        TextStyle(color = MaterialTheme.colorScheme.primary, fontSize = 11.dp.toSp(), fontWeight = FontWeight.Bold)
    }
    Canvas(Modifier.width(MarksWidth).fillMaxHeight()) {
        var top = 0f
        for (entry in entries) {
            val height = metrics.height(entry)
            val center = Offset(size.width / 2, top + height / 2)
            when (val mark = entry.mark) {
                is EdgeIndex.Mark.Letter -> {
                    val text = measurer.measure(mark.letter, letterStyle)
                    drawText(text, topLeft = Offset(center.x - text.size.width / 2f, center.y - text.size.height / 2f))
                }
                is EdgeIndex.Mark.Dot -> {
                    val diameter = if (entry.target == touched) TouchedDotSize else DotSize
                    drawCircle(mark.status.token().pick(dark), radius = diameter.toPx() / 2, center = center)
                }
            }
            top += height
        }
    }
}

@Composable
private fun Bubble(label: EdgeIndexLabel, modifier: Modifier = Modifier) {
    Surface(
        shape = RoundedCornerShape(topStart = Tokens.Radius.xl, topEnd = Tokens.Radius.xl, bottomStart = Tokens.Radius.xl, bottomEnd = Tokens.Radius.xs),
        color = MaterialTheme.colorScheme.primaryContainer,
        contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
        shadowElevation = 6.dp,
        modifier = modifier,
    ) {
        Row(
            Modifier.heightIn(min = 56.dp).widthIn(max = 280.dp).padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.s),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
        ) {
            label.status?.let { Box(Modifier.size(10.dp).background(it.token().current, CircleShape)) }
            Column {
                Text(label.section, style = MaterialTheme.typography.labelMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(label.title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
    }
}
