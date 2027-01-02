package org.sheprd.remote.ui.design

import android.text.format.DateFormat
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.UnfoldMore
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import java.util.Date
import kotlinx.coroutines.delay
import org.sheprd.model.RowText
import org.sheprd.model.TimeLimit

/** What the running turn does: the call it is at, if any, and since when. */
internal data class RunningWork(val tool: String?, val startedMs: Long?)

/** What the time left offers at a tap. */
internal enum class TimerAction { EXTEND, PICK, OFF }

/**
 * The line above the composer: what the agent is doing and for how long, then
 * the time until Sheprd stops it. Between turns the countdown stands alone.
 * Matches iOS's `RunningLine`, which a chat with no limit shows too.
 */
@Composable
internal fun RunningLine(
    /** Null between turns. */
    working: RunningWork?,
    limit: TimeLimit,
    modifier: Modifier = Modifier,
    /** Null where the countdown only shows. */
    onAction: ((TimerAction) -> Unit)? = null,
    clock: () -> Long = System::currentTimeMillis,
) {
    val style = MaterialTheme.typography.labelLarge.copy(color = MaterialTheme.colorScheme.onSurface)
    Row(
        modifier.fillMaxWidth().heightIn(min = Tokens.Size.tapTargetAndroid).padding(horizontal = Tokens.Space.s),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        if (limit.reached && working == null) {
            Text(
                buildAnnotatedString {
                    withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { append("Time is up.") }
                    append(" Send a message to go on.")
                },
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurface,
            )
            return@Row
        }
        val now = everySecond(limit.endsMs, clock)
        if (working != null) {
            WorkingOrbit(size = Tokens.Icon.sm)
            Text(working.tool ?: "Thinking", Modifier.weight(1f), style = style, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (working.startedMs != null) {
                Text(
                    RowText.elapsedTimerLabel(working.startedMs, now),
                    style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                )
            }
            if (!limit.reached) VerticalDivider(Modifier.heightIn(max = Tokens.Icon.md))
        }
        if (!limit.reached) TimeLeft(limit.left(now), alone = working == null, onAction)
    }
}

/** The clock ring and the time left, red in the last minute, and the menu it opens. */
@Composable
private fun TimeLeft(left: Long, alone: Boolean, onAction: ((TimerAction) -> Unit)?) {
    var open by remember { mutableStateOf(false) }
    val urgent = left <= TimeLimit.URGENT
    val ink = (if (urgent) Tokens.StatusInk.blocked else Tokens.StatusInk.working).current
    Box {
        val tap = if (onAction == null) Modifier else
            Modifier.clip(RoundedCornerShape(Tokens.Radius.sm))
                .clickable(onClickLabel = "Add time, change it, or turn it off", role = Role.Button) { open = true }
        Row(
            (if (alone) Modifier.fillMaxWidth() else Modifier).then(tap)
                .heightIn(min = Tokens.Size.tapTargetAndroid)
                // Inside the clip, so the ring's stroke stays whole.
                .padding(horizontal = Tokens.Space.xs)
                .testTag("chat-time-limit")
                .semantics(mergeDescendants = true) { contentDescription = "Sheprd stops the agent in ${TimeLimit.spoken(left)}" },
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s),
        ) {
            TimeRing(left, (if (urgent) Tokens.Status.blocked else Tokens.Status.working).current)
            val style = MaterialTheme.typography.labelLarge.copy(color = MaterialTheme.colorScheme.onSurface)
            if (alone) Text("Stops in", Modifier.clearAndSetSemantics {}, style = style)
            Text(
                TimeLimit.clock(left),
                Modifier.clearAndSetSemantics {},
                style = style.copy(fontFeatureSettings = "tnum"),
                fontWeight = FontWeight.SemiBold,
                color = ink,
                maxLines = 1,
            )
            if (alone && onAction != null) {
                Spacer(Modifier.weight(1f))
                Icon(Icons.Rounded.UnfoldMore, null, Modifier.size(Tokens.Icon.md), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        if (onAction != null) {
            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                fun pick(action: TimerAction) { open = false; onAction(action) }
                DropdownMenuItem(text = { Text("Add 15 minutes") }, onClick = { pick(TimerAction.EXTEND) })
                DropdownMenuItem(text = { Text("Change time…") }, onClick = { pick(TimerAction.PICK) })
                DropdownMenuItem(text = { Text("Turn off", color = Tokens.StatusInk.blocked.current) }, onClick = { pick(TimerAction.OFF) })
            }
        }
    }
}

/** The time by [clock], read again as each second before [endsMs] starts. */
@Composable
private fun everySecond(endsMs: Long, clock: () -> Long): Long {
    var now by remember(endsMs) { mutableLongStateOf(clock()) }
    LaunchedEffect(endsMs) {
        while (true) {
            now = clock()
            delay(Math.floorMod(endsMs - now, 1000L).let { if (it == 0L) 1000L else it })
        }
    }
    return now
}

/** A clock whose rim is what is left of the last hour, full before it. */
@Composable
private fun TimeRing(left: Long, color: Color) {
    val share = (left / 3600f).coerceAtMost(1f)
    Box(
        Modifier.size(Tokens.Icon.sm).drawWithCache {
            val stroke = Stroke(width = Tokens.Size.orbitStroke.toPx(), cap = StrokeCap.Round)
            val (w, h) = size.width to size.height
            onDrawBehind {
                drawCircle(color.copy(alpha = Tokens.Opacity.orbitTrack), style = stroke)
                drawArc(color, startAngle = -90f, sweepAngle = 360f * share, useCenter = false, style = stroke)
                drawLine(color, Offset(w / 2, h * 0.26f), Offset(w / 2, h / 2), stroke.width, StrokeCap.Round)
                drawLine(color, Offset(w / 2, h / 2), Offset(w * 0.66f, h * 0.62f), stroke.width, StrokeCap.Round)
            }
        },
    )
}

/** Picks how long the agent may go on. Matches iOS's `TimeLimitSheet`. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TimeLimitSheet(running: Boolean, onStart: (Long) -> Unit, onDismiss: () -> Unit) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        TimeLimitSheetContent(running) { seconds ->
            onStart(seconds)
            onDismiss()
        }
    }
}

/** The sheet's content, apart from the sheet itself so the catalog and tests can draw it. */
@Composable
internal fun TimeLimitSheetContent(
    /** A limit is counting down already, which this replaces. */
    running: Boolean,
    clock: () -> Long = System::currentTimeMillis,
    onStart: (Long) -> Unit,
) {
    var seconds by remember { mutableLongStateOf(TimeLimit.USUAL) }
    var now by remember { mutableLongStateOf(clock()) }
    LaunchedEffect(Unit) {
        while (true) {
            now = clock()
            delay(60_000 - now % 60_000)
        }
    }
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = Tokens.Space.xl).padding(bottom = Tokens.Space.xxxl),
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.l),
    ) {
        Text("Stop this chat in", Modifier.semantics { heading() }, color = MaterialTheme.colorScheme.onSurface, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
        Column(Modifier.selectableGroup(), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            TimeLimit.CHOICES.chunked(3).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                    row.forEach { value -> Length(value, value == seconds, Modifier.weight(1f)) { seconds = value } }
                }
            }
        }
        val end = DateFormat.getTimeFormat(LocalContext.current).format(Date(now + seconds * 1000))
        Text(
            "At $end Sheprd stops the agent, even mid-task. Only you can start it again.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Button(onClick = { onStart(seconds) }, Modifier.fillMaxWidth().heightIn(min = Tokens.Size.tapTargetAndroid).testTag("time-limit-start")) {
            Text(if (running) "Change Timer" else "Start Timer")
        }
    }
}

@Composable
private fun Length(seconds: Long, picked: Boolean, modifier: Modifier, onPick: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Box(
        modifier.clip(RoundedCornerShape(Tokens.Radius.md))
            .background(if (picked) colors.primary else colors.surfaceContainerHighest)
            .selectable(picked, role = Role.RadioButton, onClick = onPick)
            .heightIn(min = Tokens.Size.tapTargetAndroid + Tokens.Space.m)
            .padding(Tokens.Space.s),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            TimeLimit.name(seconds),
            style = MaterialTheme.typography.titleSmall,
            color = if (picked) colors.onPrimary else colors.onSurface,
            textAlign = TextAlign.Center,
        )
    }
}
