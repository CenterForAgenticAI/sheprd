package org.sheprd.remote.ui.design

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Error
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.PathEffect
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.tooling.preview.Preview
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.sheprd.model.ChatRowState
import org.sheprd.model.ChatRowStatus
import org.sheprd.model.Home
import org.sheprd.remote.ui.theme.SheprdTheme
import kotlin.math.PI

/** How long a restart that was accepted keeps its button busy if the chat's status does not change. */
private const val RESTART_SETTLES_MS = 10_000L

/** How often a line that says "3m ago" reads the clock. */
private const val AGE_TICK_MS = 30_000L

/** What [StatusGlyph] is called where no words stand beside it. */
private val ChatRowState.label: String
    get() = when (this) {
        ChatRowState.WORKING -> "Working"
        ChatRowState.ASKING -> "Needs an answer"
        ChatRowState.SIGN_IN -> "Needs you to sign in"
        ChatRowState.FAILED -> "Failed"
        ChatRowState.BACKGROUND -> "Still running"
        ChatRowState.FINISHED -> "Finished"
        ChatRowState.STARTING -> "Starting"
        ChatRowState.IDLE -> "Idle"
        ChatRowState.REPORTED -> "Reported"
    }

/** The words' color beside a [StatusGlyph]; muted where nothing calls for a look. */
private fun ChatRowState.ink(): ThemedColor = when (this) {
    ChatRowState.WORKING -> Tokens.StatusInk.working
    ChatRowState.ASKING, ChatRowState.SIGN_IN, ChatRowState.FAILED -> Tokens.StatusInk.blocked
    ChatRowState.FINISHED -> Tokens.StatusInk.done
    ChatRowState.BACKGROUND, ChatRowState.STARTING, ChatRowState.IDLE, ChatRowState.REPORTED -> Tokens.StatusInk.unknown
}

/**
 * What a chat is doing, in one `Tokens.Icon.xs` glyph: the working orbit, a
 * red dot when it needs you, a red x when it failed, a ringed dot while only
 * background work runs, a teal dot when finished, a dashed ring while
 * starting, a green ring when idle, and a ringed check once a managed agent
 * reported. The two dots, told apart by color
 * alone, become an exclamation mark and a check when Color Correction is on.
 */
@Composable
fun StatusGlyph(
    state: ChatRowState,
    modifier: Modifier = Modifier,
    differentiateWithoutColor: Boolean = rememberDifferentiateWithoutColor(),
) {
    val named = modifier.size(Tokens.Icon.xs).semantics { contentDescription = state.label }
    when (state) {
        ChatRowState.WORKING -> WorkingOrbit(modifier.padding(Tokens.Size.orbitStroke / 2), size = Tokens.Icon.xs - Tokens.Size.orbitStroke)
        ChatRowState.ASKING, ChatRowState.SIGN_IN -> {
            val red = Tokens.Status.blocked.current
            if (differentiateWithoutColor) {
                Icon(Icons.Rounded.Error, contentDescription = null, tint = red, modifier = named)
            } else {
                Canvas(named) { drawCircle(red, radius = size.minDimension / 3f) }
            }
        }
        ChatRowState.FINISHED -> {
            val teal = Tokens.Status.done.current
            if (differentiateWithoutColor) {
                Icon(Icons.Rounded.CheckCircle, contentDescription = null, tint = teal, modifier = named)
            } else {
                Canvas(named) { drawCircle(teal, radius = size.minDimension / 3f) }
            }
        }
        ChatRowState.FAILED -> {
            val red = Tokens.Status.blocked.current
            Canvas(named) {
                val near = size.minDimension / 4f
                val far = size.minDimension - near
                val width = Tokens.Space.xxs.toPx()
                drawLine(red, Offset(near, near), Offset(far, far), width, StrokeCap.Round)
                drawLine(red, Offset(far, near), Offset(near, far), width, StrokeCap.Round)
            }
        }
        ChatRowState.BACKGROUND -> {
            val amber = Tokens.Status.working.current
            Canvas(named) {
                drawCircle(amber, radius = ringRadius, style = ring())
                drawCircle(amber, radius = size.minDimension / 6f)
            }
        }
        ChatRowState.STARTING -> {
            val gray = Tokens.Status.unknown.current
            Canvas(named) {
                // Eight dashes that close the circle evenly.
                val step = (2.0 * PI * ringRadius / 8.0).toFloat()
                drawCircle(gray, radius = ringRadius, style = ring(PathEffect.dashPathEffect(floatArrayOf(step * 0.55f, step * 0.45f))))
            }
        }
        ChatRowState.IDLE -> {
            val green = Tokens.Status.idle.current
            Canvas(named) { drawCircle(green, radius = ringRadius, style = ring()) }
        }
        ChatRowState.REPORTED -> {
            val teal = Tokens.Status.done.current
            Canvas(named) {
                val unit = size.minDimension / 16f
                val width = Tokens.Size.orbitStroke.toPx() * 0.8f
                drawCircle(teal, radius = 6.8f * unit, style = Stroke(width))
                drawLine(teal, Offset(5.2f * unit, 8.3f * unit), Offset(7.2f * unit, 10.3f * unit), width, StrokeCap.Round)
                drawLine(teal, Offset(7.2f * unit, 10.3f * unit), Offset(10.8f * unit, 6f * unit), width, StrokeCap.Round)
            }
        }
    }
}

private val DrawScope.ringRadius: Float get() = (size.minDimension - Tokens.Size.orbitStroke.toPx()) / 2f - Tokens.Size.orbitStroke.toPx() / 2f

private fun DrawScope.ring(dashes: PathEffect? = null) = Stroke(width = Tokens.Size.orbitStroke.toPx(), pathEffect = dashes)

/**
 * A chat row's status line, at the end of its footer: a [StatusGlyph]
 * and what `ChatRowStatus` says of the chat, such as "Working · 4m 12s",
 * which counts up here so the rest of the row stays still. [read] says it
 * another way, as for a managed agent.
 */
@Composable
fun StatusLine(
    chat: Home.ChatRow,
    modifier: Modifier = Modifier,
    showGlyph: Boolean = true,
    reserveClockWidth: Boolean = false,
    read: (Home.ChatRow, Long) -> ChatRowStatus = ChatRowStatus::of,
) {
    var nowMs by remember(chat) { mutableLongStateOf(System.currentTimeMillis()) }
    val status = read(chat, nowMs)
    if (status.tellsTime) {
        LaunchedEffect(chat) {
            val tick = if (status.state == ChatRowState.WORKING) 1_000L else AGE_TICK_MS
            while (true) {
                delay(tick)
                nowMs = System.currentTimeMillis()
            }
        }
    }
    val style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.Medium, fontFeatureSettings = "tnum")
    Row(
        modifier = if (reserveClockWidth && status.tellsTime) modifier.clockWidth(chat, status.state, style) else modifier,
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s),
    ) {
        // The words beside it say the same.
        if (showGlyph) StatusGlyph(status.state, Modifier.clearAndSetSemantics {})
        Text(
            text = status.text,
            style = style,
            color = status.state.ink().current,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** Keep the host and clock on the same lines as digits and units change. */
@Composable
private fun Modifier.clockWidth(chat: Home.ChatRow, state: ChatRowState, style: TextStyle): Modifier {
    val running = state == ChatRowState.WORKING
    val origin = (if (running) chat.summary?.turnStartedMs else chat.summary?.lastTurnEndedMs) ?: return this
    val measurer = rememberTextMeasurer(cacheSize = 0)
    val width = remember(measurer, style, state) {
        // Use the row's formatter for both “59m 59s” / “99h 59m” and “just now” / “59m ago”.
        fun widthAt(seconds: Long): Int {
            val text = ChatRowStatus.of(chat, origin + seconds * 1000).text
            return measurer.measure(text, style, maxLines = 1).size.width
        }
        if (running) maxOf(widthAt(3599), widthAt(99 * 3600L + 59 * 60))
        else maxOf(widthAt(0), widthAt(59 * 60L))
    }
    val words = with(LocalDensity.current) { width.toDp() }
    return widthIn(min = Tokens.Icon.xs + Tokens.Space.s + words).wrapContentWidth(Alignment.End)
}

/**
 * Restarts a failed agent: busy from the tap until the chat's status moves on
 * and takes the button away, or ready again when [onRestart] says why not.
 */
@Composable
internal fun RestartButton(onRestart: suspend () -> String?, modifier: Modifier = Modifier) {
    val scope = rememberCoroutineScope()
    var restarting by remember { mutableStateOf(false) }
    SheprdButton(
        text = if (restarting) "Restarting…" else "Restart agent",
        onClick = {
            if (!restarting) {
                restarting = true
                scope.launch {
                    if (onRestart() == null) delay(RESTART_SETTLES_MS)
                    restarting = false
                }
            }
        },
        modifier = modifier,
        role = ButtonRole.SECONDARY,
        enabled = !restarting,
    )
}

@Preview(name = "Status glyphs")
@Composable
private fun StatusGlyphPreview() {
    SheprdTheme {
        Column(Modifier.padding(Tokens.Space.xl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            listOf(false, true).forEach { correction ->
                Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                    ChatRowState.entries.forEach { StatusGlyph(it, differentiateWithoutColor = correction) }
                }
            }
        }
    }
}
