package org.sheprd.remote.ui.chat

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.BugReport
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Checklist
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.Dashboard
import androidx.compose.material.icons.rounded.RadioButtonUnchecked
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material.icons.rounded.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.RailAction
import org.sheprd.model.RailBadge
import org.sheprd.model.RailButton
import org.sheprd.model.RailCell
import org.sheprd.model.RailCheckItem
import org.sheprd.model.RailComponent
import org.sheprd.model.RailKvRow
import org.sheprd.model.RailListItem
import org.sheprd.model.RailMetric
import org.sheprd.model.RailPanel
import org.sheprd.model.RailPicks
import org.sheprd.model.RailTone
import org.sheprd.remote.ui.design.ButtonRole
import org.sheprd.remote.ui.design.IconCircleButton
import org.sheprd.remote.ui.design.Pill
import org.sheprd.remote.ui.design.SheprdButton
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.theme.LocalCodeFontFamily

/** The narrowest a table's column gets before the table scrolls sideways. */
private val COLUMN = 104.dp

/** The widest a key gets, so its value keeps most of the line. */
private val KEY = 140.dp

/** A bar's height. */
private val BAR = 6.dp

/** How tall a prompt to confirm grows before it scrolls. */
private val PROMPT = 320.dp

/** The same tone for text. */
private val RailTone.ink: Color
    @Composable get() = when (this) {
        RailTone.NORMAL -> MaterialTheme.colorScheme.onSurface
        RailTone.MUTED -> MaterialTheme.colorScheme.onSurfaceVariant
        RailTone.ACCENT -> MaterialTheme.colorScheme.primary
        RailTone.SUCCESS -> Tokens.ToneInk.ready.current
        RailTone.WARNING -> Tokens.ToneInk.waiting.current
        RailTone.DANGER -> Tokens.ToneInk.attention.current
        RailTone.PURPLE -> Tokens.ToneInk.merged.current
    }

/** The same tone for dots, bars, and tints. */
private val RailTone.fill: Color
    @Composable get() = when (this) {
        RailTone.NORMAL, RailTone.ACCENT -> MaterialTheme.colorScheme.primary
        RailTone.MUTED -> Tokens.Tone.other.current
        RailTone.SUCCESS -> Tokens.Tone.ready.current
        RailTone.WARNING -> Tokens.Tone.waiting.current
        RailTone.DANGER -> Tokens.Tone.attention.current
        RailTone.PURPLE -> Tokens.Tone.merged.current
    }

/** The glyph for the icon a panel names, or a plain panel. */
internal fun railIcon(name: String?): ImageVector = when (name) {
    "check", "checks", "test", "tests" -> Icons.Rounded.CheckCircle
    "checklist", "list", "todo" -> Icons.Rounded.Checklist
    "shield", "security", "lock" -> Icons.Rounded.Shield
    "chart", "graph", "gauge" -> Icons.Rounded.BarChart
    "bug" -> Icons.Rounded.BugReport
    "warning", "alert" -> Icons.Rounded.Warning
    "clock", "timer" -> Icons.Rounded.Schedule
    "terminal", "shell" -> Icons.Rounded.Terminal
    else -> Icons.Rounded.Dashboard
}

@Composable
internal fun RailBadgePill(badge: RailBadge, modifier: Modifier = Modifier) {
    Pill(badge.text, modifier, tone = badge.tone.fill, toneInk = badge.tone.ink)
}

/**
 * A panel an agent or an automation shows beside a chat, drawn from its data
 * (`sheprd_chat_protocol::RailPanel`). Boxes, switches, and choices keep what
 * the person set here only. A button that sends shows the whole prompt first;
 * one that merges opens the pull request, which asks there.
 */
@Composable
internal fun RailPanelView(
    panel: RailPanel,
    actions: RailActions,
    picks: RailPicks,
    onPick: ((RailPicks) -> RailPicks) -> Unit,
    modifier: Modifier = Modifier,
    owner: String? = null,
) {
    val set = Picker(picks, onPick)
    var confirming by remember { mutableStateOf<String?>(null) }
    val perform = { action: RailAction ->
        when (action) {
            is RailAction.Draft -> actions.draft?.invoke(action.prompt)
            is RailAction.Send -> confirming = action.prompt
            is RailAction.OpenUrl -> actions.openLink(action.url)
            is RailAction.Copy -> actions.copy(action.text)
            is RailAction.MergePullRequest -> action.pull.summary(emptyList())?.let(actions.openPullRequest)
        }
        Unit
    }
    SheetCard(modifier) {
        Column(Modifier.padding(Tokens.Space.l), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            if (panel.badge != null || owner != null) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                    panel.badge?.let { RailBadgePill(it) }
                    owner?.let { Muted("From $it") }
                }
            }
            panel.belowHeader?.let { RailProgressView(it) }
            if (panel.body.isEmpty() && panel.belowHeader == null && panel.badge == null) Muted("Nothing to show yet")
            panel.body.forEachIndexed { at, part -> Component(part, at, actions, set, perform) }
        }
    }
    confirming?.let { prompt ->
        AlertDialog(
            onDismissRequest = { confirming = null },
            title = { Text("Send this message?") },
            text = { Text(prompt, Modifier.sizeIn(maxHeight = PROMPT).verticalScroll(rememberScrollState())) },
            confirmButton = {
                SheprdButton("Send", onClick = { confirming = null; actions.send?.invoke(prompt) })
            },
            dismissButton = { SheprdButton("Cancel", onClick = { confirming = null }, role = ButtonRole.QUIET) },
        )
    }
}

/** Reads and keeps what the person set in one panel. */
private class Picker(val picks: RailPicks, val pick: ((RailPicks) -> RailPicks) -> Unit)

@Composable
private fun Component(component: RailComponent, at: Int, actions: RailActions, set: Picker, perform: (RailAction) -> Unit) {
    when (component) {
        is RailComponent.Text -> Text(
            component.text,
            style = if (component.mono) code() else MaterialTheme.typography.bodyMedium,
            fontWeight = if (component.bold) FontWeight.SemiBold else null,
            color = component.tone.ink,
        )
        is RailComponent.Progress -> RailProgressView(component)
        is RailComponent.Score -> Score(component)
        is RailComponent.StatStrip -> Strip { component.items.forEach { RailBadgePill(it) } }
        is RailComponent.Checklist -> Column { component.items.forEach { CheckRow(it, set) } }
        is RailComponent.Rows -> Column { component.items.forEach { ListRow(it, actions, perform) } }
        is RailComponent.Grid -> Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            component.items.chunked(component.cols).forEach { row ->
                Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                    row.forEach { Metric(it, Modifier.weight(1f)) }
                    repeat(component.cols - row.size) { Box(Modifier.weight(1f)) }
                }
            }
        }
        is RailComponent.Metric -> Metric(component.metric)
        is RailComponent.Kv -> Column { component.rows.forEach { KvRow(it, actions) } }
        is RailComponent.Callout -> Column(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(Tokens.Radius.xs))
                .background(component.tone.fill.copy(alpha = Tokens.Opacity.bannerFill))
                .padding(Tokens.Space.l),
            verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs),
        ) {
            component.title?.let { Text(it, style = MaterialTheme.typography.titleSmall, color = component.tone.ink) }
            Text(component.text, style = MaterialTheme.typography.bodyMedium)
        }
        is RailComponent.Group -> Group(component, "group:$at", set)
        is RailComponent.Choice -> Choice(component, set)
        is RailComponent.Toggle -> Toggle(component, set)
        is RailComponent.Actions -> {
            val buttons = component.buttons.filter { it.shows(actions) }
            if (buttons.isNotEmpty()) Strip {
                buttons.forEachIndexed { at, button ->
                    SheprdButton(
                        button.label,
                        onClick = { perform(button.action) },
                        role = when {
                            button.tone == RailTone.DANGER -> ButtonRole.DESTRUCTIVE
                            at == 0 -> ButtonRole.PROMINENT
                            else -> ButtonRole.SECONDARY
                        },
                    )
                }
            }
        }
        is RailComponent.Table -> Table(component)
        is RailComponent.Log -> Column(
            Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(Tokens.Radius.xs))
                .background(MaterialTheme.colorScheme.surfaceContainerLowest)
                .horizontalScroll(rememberScrollState())
                .padding(Tokens.Space.m),
        ) {
            component.lines.forEach { Text(it.text, style = code(), color = it.tone.ink, softWrap = false) }
        }
        RailComponent.Divider -> HorizontalDivider()
    }
}

/** Hidden while its conditions are not checked here, or when the chat takes no prompts. */
internal fun RailButton.shows(actions: RailActions): Boolean = !conditional && when (action) {
    is RailAction.Draft -> actions.draft != null
    is RailAction.Send -> actions.send != null
    is RailAction.OpenUrl, is RailAction.Copy, is RailAction.MergePullRequest -> true
}

@Composable
private fun code() = MaterialTheme.typography.bodySmall.copy(fontFamily = LocalCodeFontFamily.current)

@Composable
private fun Muted(text: String, modifier: Modifier = Modifier) {
    Text(text, modifier, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Strip(content: @Composable () -> Unit) {
    FlowRow(
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.s),
    ) { content() }
}

@Composable
internal fun RailProgressView(progress: RailComponent.Progress, legend: Boolean = true) {
    val value = progress.value
    val max = progress.max.coerceAtLeast(1)
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
        if (progress.label != null) {
            Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                Text(progress.label.orEmpty(), Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                if (value != null && progress.segments.isEmpty()) Muted("$value of ${progress.max}")
            }
        }
        val bar = Modifier.fillMaxWidth().height(BAR).clip(RoundedCornerShape(50))
        val track = MaterialTheme.colorScheme.surfaceContainerHighest
        when {
            progress.segments.isNotEmpty() -> {
                // Together they fill the bar, whatever `max` says, as on the desktop.
                val total = progress.segments.sumOf { it.value.toDouble() }
                val said = progress.segments.joinToString { "${it.label} ${it.value}" }
                Row(bar.background(track).clearAndSetSemantics { contentDescription = said }) {
                    progress.segments.filter { it.value > 0 }.forEach {
                        Box(Modifier.weight((it.value / total).toFloat()).fillMaxHeight().background(it.tone.fill))
                    }
                }
            }
            progress.indeterminate || value == null -> LinearProgressIndicator(bar, color = progress.tone.fill, trackColor = track)
            else -> LinearProgressIndicator(
                progress = { (value.toDouble() / max).toFloat().coerceIn(0f, 1f) },
                modifier = bar, color = progress.tone.fill, trackColor = track, gapSize = 0.dp, drawStopIndicator = {},
            )
        }
        if (legend && progress.segments.isNotEmpty()) {
            Strip {
                progress.segments.forEach {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
                        Box(Modifier.size(6.dp).background(it.tone.fill, CircleShape))
                        Muted(it.label)
                    }
                }
            }
        }
        progress.caption?.let { Muted(it) }
    }
}

@Composable
private fun Score(score: RailComponent.Score) {
    val max = score.max.coerceIn(1, 10)
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            Text(score.label.orEmpty(), Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
            Muted("${score.value} of ${score.max}")
        }
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
            repeat(max) {
                val on = it < score.value
                Box(
                    Modifier.weight(1f).height(BAR).clip(RoundedCornerShape(50))
                        .background(if (on) score.tone.fill else MaterialTheme.colorScheme.surfaceContainerHighest),
                )
            }
        }
        score.hint?.let { Muted(it) }
    }
}

@Composable
private fun CheckRow(item: RailCheckItem, set: Picker) {
    val checked = if (item.interactive) set.picks.isOn(item.id, item.checked) else item.checked
    Row(
        Modifier
            .fillMaxWidth()
            .then(
                if (item.interactive) {
                    Modifier.toggleable(checked, role = Role.Checkbox) { on -> set.pick { it.set(item.id, on, item.checked) } }
                        .sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
                } else {
                    Modifier.semantics(mergeDescendants = true) { stateDescription = if (checked) "Done" else "Not done" }
                },
            )
            .padding(vertical = Tokens.Space.xs),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        Icon(
            if (checked) Icons.Rounded.CheckCircle else Icons.Rounded.RadioButtonUnchecked,
            contentDescription = null,
            tint = if (checked) Tokens.Tone.ready.current else MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(Tokens.Icon.sm),
        )
        Column(Modifier.weight(1f)) {
            Text(item.label, style = MaterialTheme.typography.bodyMedium)
            item.detail?.let { Muted(it) }
        }
        item.badge?.let { RailBadgePill(it) }
    }
}

@Composable
private fun ListRow(item: RailListItem, actions: RailActions, perform: (RailAction) -> Unit) {
    // A row never sends: its prompt goes to the message box.
    val action = when (val named = item.action) {
        is RailAction.Send -> RailAction.Draft(named.prompt)
        else -> named
    }?.takeIf { it !is RailAction.MergePullRequest && (it !is RailAction.Draft || actions.draft != null) }
    Row(
        Modifier
            .fillMaxWidth()
            .then(
                if (action != null) {
                    Modifier.clickable(role = Role.Button) { perform(action) }.sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
                } else {
                    Modifier
                },
            )
            .padding(vertical = Tokens.Space.s),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        RailDot(if (item.dot == RailTone.NORMAL) MaterialTheme.colorScheme.onSurfaceVariant else item.dot.fill)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
            Text(
                item.title,
                style = if (item.mono) code() else MaterialTheme.typography.bodyMedium,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
            item.subtitle?.let { Muted(it) }
            item.spark?.let { spark ->
                LinearProgressIndicator(
                    progress = { spark / 100f },
                    modifier = Modifier.fillMaxWidth().height(3.dp),
                    color = item.dot.fill,
                    trackColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                    gapSize = 0.dp,
                    drawStopIndicator = {},
                )
            }
        }
        item.value?.let { Muted(it) }
        item.badge?.let { RailBadgePill(it) }
        if (action != null) Chevron()
    }
}

@Composable
private fun Metric(metric: RailMetric, modifier: Modifier = Modifier) {
    Column(modifier) {
        Muted(metric.label)
        Text(metric.value, style = MaterialTheme.typography.titleLarge, color = metric.tone.ink)
        metric.delta?.let { Muted(it) }
    }
}

@Composable
private fun KvRow(row: RailKvRow, actions: RailActions) {
    val url = row.url
    Row(
        Modifier
            .fillMaxWidth()
            .then(
                if (url != null) {
                    Modifier.clickable(role = Role.Button) { actions.openLink(url) }.sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
                } else {
                    Modifier
                },
            )
            .padding(vertical = Tokens.Space.xs),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        Muted(row.key, Modifier.widthIn(max = KEY))
        Text(
            row.value,
            Modifier.weight(1f),
            textAlign = TextAlign.End,
            style = if (row.mono) code() else MaterialTheme.typography.bodyMedium,
            color = if (url != null) MaterialTheme.colorScheme.primary else Color.Unspecified,
        )
        row.badge?.let { RailBadgePill(it) }
        if (row.copy) IconCircleButton(Icons.Rounded.ContentCopy, "Copy ${row.key}", onClick = { actions.copy(row.value) })
    }
}

@Composable
private fun Group(group: RailComponent.Group, id: String, set: Picker) {
    val open = set.picks.isOn(id, group.open)
    Column {
        Row(
            Modifier
                .fillMaxWidth()
                .clickable(role = Role.Button) { set.pick { it.set(id, !open, group.open) } }
                .semantics { stateDescription = if (open) "Expanded" else "Collapsed" }
                .sizeIn(minHeight = Tokens.Size.tapTargetAndroid),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
        ) {
            Text(group.title, Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
            group.badge?.let { RailBadgePill(it) }
            Chevron(open)
        }
        if (open) group.items.forEach { CheckRow(it, set) }
    }
}

@Composable
private fun Choice(choice: RailComponent.Choice, set: Picker) {
    val picked = set.picks.choice(choice.id, choice.value)
    Column(Modifier.selectableGroup()) {
        choice.options.forEach { option ->
            Row(
                Modifier
                    .fillMaxWidth()
                    .selectable(option == picked, role = Role.RadioButton) { set.pick { it.choose(choice.id, option, choice.value) } }
                    .sizeIn(minHeight = Tokens.Size.tapTargetAndroid),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
            ) {
                RadioButton(selected = option == picked, onClick = null)
                Text(option, style = MaterialTheme.typography.bodyMedium)
            }
        }
    }
}

@Composable
private fun Toggle(toggle: RailComponent.Toggle, set: Picker) {
    val on = set.picks.isOn(toggle.id, toggle.value)
    Row(
        Modifier
            .fillMaxWidth()
            .toggleable(on, role = Role.Switch) { now -> set.pick { it.set(toggle.id, now, toggle.value) } }
            .sizeIn(minHeight = Tokens.Size.tapTargetAndroid),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(toggle.label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
        Switch(checked = on, onCheckedChange = null)
    }
}

@Composable
private fun Table(table: RailComponent.Table) {
    val columns = maxOf(table.columns.size, table.rows.maxOfOrNull { it.size } ?: 0)
    Column(Modifier.horizontalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            repeat(columns) { Muted(table.columns.getOrNull(it).orEmpty(), Modifier.width(COLUMN)) }
        }
        table.rows.forEach { row ->
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                repeat(columns) { Cell(row.getOrNull(it) ?: RailCell("")) }
            }
        }
    }
}

@Composable
private fun Cell(cell: RailCell) {
    Box(Modifier.width(COLUMN)) {
        val badge = cell.badge
        if (badge != null) RailBadgePill(RailBadge(cell.text, badge)) else Text(cell.text, style = MaterialTheme.typography.bodySmall)
    }
}
