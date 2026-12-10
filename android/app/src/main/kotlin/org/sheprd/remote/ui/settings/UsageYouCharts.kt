package org.sheprd.remote.ui.settings

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.drawText
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import org.sheprd.model.UsageFormat
import org.sheprd.model.YouDay
import org.sheprd.model.YouFormat
import org.sheprd.model.YouSummary

/**
 * Your active hours under the agents' hours, one bar per day. Touching a bar
 * selects it at once and dragging moves the selection; tapping the selected
 * bar again clears it.
 */
@Composable
internal fun YouHoursPerDayChart(summary: YouSummary) {
    val days = summary.days
    var selected by remember(summary) { mutableStateOf<Int?>(null) }
    val maxTotal = remember(summary) { days.maxOfOrNull { it.activeMs + it.agentMs } ?: 0L }
    val you = youColor()
    val agents = agentsColor()
    val track = MaterialTheme.colorScheme.surfaceVariant
    val label = MaterialTheme.typography.labelSmall
    val muted = MaterialTheme.colorScheme.onSurfaceVariant

    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        val day = selected?.let { days.getOrNull(it) }
        Text(
            day?.let { YouFormat.dayDetail(it, summary.zone) } ?: "Touch a bar to see that day",
            style = MaterialTheme.typography.labelMedium,
            color = if (day == null) muted else MaterialTheme.colorScheme.onSurface,
            maxLines = 1,
        )
        Canvas(
            modifier = Modifier
                .fillMaxWidth()
                .height(150.dp)
                .semantics { contentDescription = "Hours per day, ${days.size} days. Touch a bar for details." }
                .pointerInput(summary) {
                    if (days.isEmpty()) return@pointerInput
                    fun indexAt(x: Float) = (x / (size.width.toFloat() / days.size)).toInt().coerceIn(0, days.lastIndex)
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        val first = indexAt(down.position.x)
                        val wasSelected = selected == first
                        selected = first
                        var moved = false
                        while (true) {
                            val event = awaitPointerEvent()
                            val change = event.changes.firstOrNull { it.id == down.id } ?: break
                            if (!change.pressed) break
                            val index = indexAt(change.position.x)
                            if (index != selected) {
                                selected = index
                                moved = true
                            }
                            if (moved) change.consume()
                        }
                        if (!moved && wasSelected) selected = null
                    }
                },
        ) {
            if (days.isEmpty()) return@Canvas
            val slot = size.width / days.size
            val gap = (slot * 0.25f).coerceAtMost(4.dp.toPx())
            val barWidth = (slot - gap).coerceAtLeast(1f)
            drawLine(track, Offset(0f, size.height - 0.5f), Offset(size.width, size.height - 0.5f), strokeWidth = 1f)
            if (maxTotal <= 0L) return@Canvas
            days.forEachIndexed { index, point ->
                val alpha = if (selected != null && selected != index) 0.35f else 1f
                val x = index * slot + gap / 2f
                val youHeight = (point.activeMs.toDouble() / maxTotal * size.height).toFloat()
                val agentHeight = (point.agentMs.toDouble() / maxTotal * size.height).toFloat()
                drawRect(you.copy(alpha = alpha), Offset(x, size.height - youHeight), Size(barWidth, youHeight))
                drawRect(agents.copy(alpha = alpha), Offset(x, size.height - youHeight - agentHeight), Size(barWidth, agentHeight))
            }
        }
        if (days.isNotEmpty()) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                Text(YouFormat.day(days.first().at, summary.zone), style = label, color = muted)
                if (days.size > 1) Text(YouFormat.day(days.last().at, summary.zone), style = label, color = muted)
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
            Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
                ColorDot(you)
                Text("You", style = label, color = muted)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
                ColorDot(agents)
                Text("Agents", style = label, color = muted)
            }
        }
    }
}

/** Prompts by local hour; 10 pm to 5 am drawn in the agents' color. */
@Composable
internal fun YouHourHistogram(summary: YouSummary) {
    val counts = summary.hourCounts
    val peak = counts.max()
    val you = youColor()
    val night = agentsColor()
    val track = MaterialTheme.colorScheme.surfaceVariant
    val labelStyle = MaterialTheme.typography.labelSmall.copy(color = MaterialTheme.colorScheme.onSurfaceVariant)
    val measurer = rememberTextMeasurer()
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Canvas(
            Modifier
                .fillMaxWidth()
                .height(120.dp)
                .semantics { contentDescription = "Prompts by hour of day" },
        ) {
            val labelHeight = 16.dp.toPx()
            val chartHeight = size.height - labelHeight
            val slot = size.width / 24f
            val gap = (slot * 0.2f).coerceAtMost(3.dp.toPx())
            drawLine(track, Offset(0f, chartHeight - 0.5f), Offset(size.width, chartHeight - 0.5f), strokeWidth = 1f)
            counts.forEachIndexed { hour, count ->
                if (peak <= 0L || count <= 0L) return@forEachIndexed
                val height = (count.toDouble() / peak * chartHeight).toFloat()
                val color = if (hour in YouSummary.NIGHT_HOURS) night else you
                drawRect(color, Offset(hour * slot + gap / 2f, chartHeight - height), Size(slot - gap, height))
            }
            listOf(0, 6, 12, 18, 23).forEach { hour ->
                val layout = measurer.measure(hour.toString(), labelStyle)
                val center = hour * slot + slot / 2f
                val x = (center - layout.size.width / 2f).coerceIn(0f, size.width - layout.size.width)
                drawText(layout, topLeft = Offset(x, chartHeight + 2.dp.toPx()))
            }
        }
        summary.nightPercent?.let { percent ->
            Text(
                "${UsageFormat.percent(percent)} between 10 pm and 5 am",
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** One square per day in Monday-first week columns, shaded by prompts against the busiest day. */
@Composable
internal fun YouHeatmap(summary: YouSummary) {
    val weeks = remember(summary) { summary.weeks() }
    if (weeks.isEmpty()) return
    val peak = remember(summary) { summary.days.maxOf { it.prompts }.coerceAtLeast(1L) }
    val fill = agentsColor()
    val empty = MaterialTheme.colorScheme.surfaceVariant
    var selected by remember(summary) { mutableStateOf<YouDay?>(null) }
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        BoxWithConstraints(Modifier.fillMaxWidth()) {
            val cell = min(maxWidth / weeks.size, 18.dp)
            Canvas(
                Modifier
                    .size(cell * weeks.size, cell * 7)
                    .semantics { contentDescription = "Prompts every day, ${summary.days.size} days" }
                    .pointerInput(weeks) {
                        detectTapGestures { offset ->
                            val step = cell.toPx()
                            val column = (offset.x / step).toInt()
                            val row = (offset.y / step).toInt()
                            val day = weeks.getOrNull(column)?.getOrNull(row)
                            selected = if (day == null || day == selected) null else day
                        }
                    },
            ) {
                val step = cell.toPx()
                val gap = (step * 0.18f).coerceAtLeast(1f)
                val radius = CornerRadius(gap, gap)
                weeks.forEachIndexed { column, week ->
                    week.forEachIndexed { row, day ->
                        if (day == null) return@forEachIndexed
                        val color = if (day.prompts <= 0L) {
                            empty
                        } else {
                            fill.copy(alpha = 0.25f + 0.75f * (day.prompts.toFloat() / peak))
                        }
                        drawRoundRect(
                            color = color,
                            topLeft = Offset(column * step + gap / 2f, row * step + gap / 2f),
                            size = Size(step - gap, step - gap),
                            cornerRadius = radius,
                        )
                    }
                }
            }
        }
        Text(
            selected?.let { YouFormat.dayDetail(it, summary.zone) } ?: "Touch a day to see it",
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
        )
    }
}
