package org.sheprd.remote.ui.chat.component

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.key
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.sheprd.luau.Align
import org.sheprd.luau.Gap
import org.sheprd.luau.Look
import org.sheprd.luau.Node
import org.sheprd.luau.Tappable
import org.sheprd.luau.TextScale
import org.sheprd.luau.TextWeight
import org.sheprd.luau.Tone
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.theme.LocalCodeFontFamily

/** Which way the elements around one run, which turns a divider. */
internal enum class Axis { ROW, COLUMN }

/**
 * One element of a component's view (`design/components/kit.luau`), drawn as
 * the desktop draws it (`crates/sheprd-gpui/src/mods/render`) with this app's
 * tokens, type roles, and touch targets.
 */
@Composable
internal fun Element(node: Node, axis: Axis = Axis.COLUMN) {
    when (node) {
        is Node.Row -> RowElement(node)
        is Node.Column -> ColumnElement(node)
        is Node.Items -> ItemsElement(node)
        is Node.Text -> TextElement(node)
        is Node.Icon -> IconElement(node.name, node.tone.ink)
        is Node.Badge -> BadgeElement(node)
        is Node.Button -> ButtonElement(node)
        is Node.Toggle -> ToggleElement(node)
        is Node.Link -> LinkElement(node)
        is Node.Progress -> ProgressElement(node)
        is Node.Meter -> MeterElement(node)
        is Node.Tooltip -> TooltipElement(node, axis)
        is Node.Card -> CardElement(node)
        is Node.Metric -> MetricElement(node)
        is Node.Table -> TableElement(node)
        is Node.Chart -> ChartElement(node)
        // This app draws no diagrams, and its source is still worth reading.
        is Node.Diagram -> CodeElement(node.source, node.language)
        is Node.Code -> CodeElement(node.text, node.language)
        is Node.Input -> InputElement(node)
        is Node.Select -> SelectElement(node)
        is Node.Tabs -> TabsElement(node)
        is Node.Slider -> SliderElement(node)
        Node.Spacer -> Spacer(Modifier)
        Node.Divider -> if (axis == Axis.COLUMN) {
            HorizontalDivider(color = lineColor)
        } else {
            Box(Modifier.width(1.dp).height(Tokens.Icon.sm).background(lineColor))
        }
    }
}

/** Elements that fill a row or a footer rather than keep their natural width. */
internal fun grows(node: Node): Boolean = when (node) {
    is Node.Card, is Node.Chart, is Node.Code, is Node.Diagram, is Node.Input, is Node.Meter,
    is Node.Progress, is Node.Slider, is Node.Table,
    -> true
    else -> false
}

/** Elements a person uses, which keep their own place for TalkBack inside a row that is read whole. */
internal fun interactive(node: Node): Boolean = when (node) {
    is Node.Button, is Node.Toggle, is Node.Link, is Node.Tooltip, is Node.Input, is Node.Choice, is Node.Slider, is Node.Code, is Node.Diagram -> true
    is Node.Container -> node.msg != null || node.url != null || node.children.any(::interactive)
    is Node.Items -> node.children.any(::interactive)
    is Node.Card -> (node.children + node.footer).any(::interactive)
    is Node.Table -> node.rows.any { row -> row.msg != null || row.cells.any(::interactive) }
    else -> false
}

/** What an element says, for a row read as one. */
internal fun spoken(node: Node): String = when (node) {
    is Node.Text -> node.text
    is Node.Badge -> node.text
    is Node.Link -> node.label
    is Node.Metric -> "${node.value} ${node.label}"
    is Node.Meter -> listOfNotNull(node.label, percent(node.value)).joinToString(" ")
    is Node.Progress -> node.value?.let(::percent).orEmpty()
    is Node.Tooltip -> node.children.joinToString(" ", transform = ::spoken).ifEmpty { node.text }
    is Node.Container -> node.label ?: node.children.map(::spoken).filter { it.isNotEmpty() }.joinToString(" ")
    is Node.Items -> node.children.map(::spoken).filter { it.isNotEmpty() }.joinToString(", ")
    else -> ""
}

private fun percent(value: Double): String = "${(value * 100).toInt()}%"

private val Gap.dp: Dp
    get() = when (this) {
        Gap.NONE -> 0.dp
        Gap.SMALL -> Tokens.Space.xs
        Gap.NORMAL -> Tokens.Space.m
        Gap.LARGE -> Tokens.Space.l + Tokens.Space.xxs
    }

@Composable
private fun RowElement(row: Node.Row) {
    val tiles = LocalLook.current == Look.TILES
    val fits = row.children.map { child ->
        when {
            child == Node.Spacer -> Fit.SPACER
            tiles && child is Node.Metric -> Fit.TILE
            grows(child) -> Fit.GROWS
            child is Node.Text || child is Node.Container || child is Node.Metric -> Fit.YIELDS
            else -> Fit.NATURAL
        }
    }
    val metrics = row.children.any { it is Node.Metric }
    // Set as text, a number would read with the words before it.
    val gap = if (metrics && !tiles) maxOf(row.gap.dp, Tokens.Space.l) else row.gap.dp
    ElementRow(fits, gap, row.align, Modifier.tappable(row), even = tiles && metrics) {
        row.children.forEachIndexed { index, child -> key(index) { Box(contentAlignment = Alignment.CenterStart) { Element(child, Axis.ROW) } } }
    }
}

@Composable
private fun ColumnElement(column: Node.Column) {
    Column(
        Modifier.tappable(column),
        verticalArrangement = Arrangement.spacedBy(column.gap.dp, Alignment.CenterVertically),
        horizontalAlignment = when (column.align) {
            Align.STRETCH, Align.START -> Alignment.Start
            Align.CENTER -> Alignment.CenterHorizontally
            Align.END -> Alignment.End
        },
    ) {
        column.children.forEachIndexed { index, child -> key(index) { Element(child) } }
    }
}

/** A row or column that does something on a tap: a target tall enough, named, and folded or not. */
@Composable
private fun Modifier.tappable(on: Node.Container): Modifier {
    val tap = LocalComponentActions.current.tap(on) ?: return this
    val name = on.label
    val expanded = on.expanded
    return this
        .clip(lookShape(Tokens.Radius.xs))
        .clickable(role = Role.Button, onClick = tap)
        .semantics(mergeDescendants = true) {
            if (name != null) contentDescription = name
            if (expanded != null) stateDescription = if (expanded) "Expanded" else "Collapsed"
        }
        .heightIn(min = Tokens.Size.tapTargetAndroid)
        .padding(vertical = Tokens.Space.xs)
}

@Composable
private fun ItemsElement(items: Node.Items) {
    Column(Modifier.fillMaxWidth()) {
        items.children.forEachIndexed { index, child ->
            key(index) {
                if (index > 0) HorizontalDivider(color = lineColor)
                Box(Modifier.padding(vertical = Tokens.Space.s)) { Element(child) }
            }
        }
    }
}

@Composable
private fun TextElement(text: Node.Text) {
    Text(
        text.text,
        color = text.tone.ink,
        style = text.size.style,
        fontWeight = if (text.weight == TextWeight.BOLD) FontWeight.Bold else null,
        textDecoration = if (text.strike) TextDecoration.LineThrough else null,
        maxLines = if (text.truncate) 1 else Int.MAX_VALUE,
        overflow = if (text.truncate) TextOverflow.Ellipsis else TextOverflow.Clip,
    )
}

/** An app icon beside words that say the same, sized with them; nothing for a name this app has no glyph for. */
@Composable
internal fun IconElement(name: String, color: Color) {
    val glyph = componentIcon(name) ?: return
    Icon(glyph, contentDescription = null, tint = color, modifier = Modifier.size(scaled(Tokens.Icon.md)))
}

/** A glyph beside text grows with the text setting. */
@Composable
internal fun scaled(size: Dp): Dp = size * LocalDensity.current.fontScale.coerceIn(1f, 1.5f)

@Composable
private fun BadgeElement(badge: Node.Badge) {
    Text(
        badge.text,
        color = badge.tone.ink,
        style = MaterialTheme.typography.labelSmall.copy(fontWeight = FontWeight.SemiBold).looked,
        modifier = Modifier
            // Whole, wherever it sits.
            .width(IntrinsicSize.Max)
            .background(badge.tone.fill.copy(alpha = Tokens.Opacity.tint), lookShape(Tokens.Space.s))
            .padding(horizontal = Tokens.Space.s, vertical = Tokens.Space.xxs),
    )
}

@Composable
private fun ButtonElement(button: Node.Button) {
    val shell = button.shell ?: return PlainButton(button)
    Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
        PlainButton(button)
        // Whole, as a tap runs all of it.
        Text(
            shell,
            style = MaterialTheme.typography.bodySmall,
            fontFamily = LocalCodeFontFamily.current,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun PlainButton(button: Node.Button) {
    val tap = LocalComponentActions.current.tap(button)
    val enabled = !button.disabled
    val label = button.label
    val glyph = button.icon?.let(::componentIcon)
    val named = (button.shell?.let { "${button.spoken ?: label}: $it" } ?: button.spoken)?.let { name -> Modifier.semantics { contentDescription = name } } ?: Modifier
    if (label == null) {
        IconButton(
            onClick = { tap?.invoke() },
            enabled = enabled,
            modifier = Modifier.semantics { contentDescription = button.spoken ?: button.icon.orEmpty().replace('-', ' ') },
        ) {
            Icon(
                glyph ?: Icons.Rounded.Extension,
                contentDescription = null,
                tint = if (enabled) button.tone.ink else wash(0.38f),
                modifier = Modifier.size(Tokens.Icon.md),
            )
        }
        return
    }
    val (fill, ink) = if (button.filled) button.tone.solid else wash(0.08f) to button.tone.ink
    Button(
        onClick = { tap?.invoke() },
        enabled = enabled,
        shape = if (LocalLook.current == Look.INSTRUMENT) lookShape(0.dp) else ButtonDefaults.shape,
        colors = ButtonDefaults.buttonColors(containerColor = fill, contentColor = ink),
        contentPadding = ButtonDefaults.ContentPadding.takeIf { button.filled } ?: ButtonDefaults.TextButtonContentPadding,
        modifier = named,
    ) {
        if (glyph != null) {
            Icon(glyph, contentDescription = null, modifier = Modifier.size(Tokens.Icon.sm))
            Spacer(Modifier.width(Tokens.Space.s))
        }
        Text(label, style = MaterialTheme.typography.labelLarge.looked, fontWeight = if (button.filled) FontWeight.SemiBold else null)
    }
}

@Composable
private fun ToggleElement(toggle: Node.Toggle) {
    val send = LocalComponentActions.current.send
    Row(
        Modifier
            .clip(lookShape(Tokens.Radius.xs))
            .toggleable(value = toggle.on, role = Role.Switch) { send(toggle.msg) }
            .heightIn(min = Tokens.Size.tapTargetAndroid),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        Switch(checked = toggle.on, onCheckedChange = null)
        Text(toggle.label, style = TextScale.NORMAL.style, modifier = Modifier.weight(1f, fill = false))
    }
}

@Composable
private fun LinkElement(link: Node.Link) {
    val open = LocalComponentActions.current.open
    Box(
        Modifier
            .clip(lookShape(Tokens.Radius.xs))
            .clickable(onClickLabel = "Open link", role = Role.Button) { open(link.url) }
            .sizeIn(minWidth = Tokens.Size.tapTargetAndroid, minHeight = Tokens.Size.tapTargetAndroid),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(link.label, color = MaterialTheme.colorScheme.primary, style = TextScale.NORMAL.style, textDecoration = TextDecoration.Underline)
    }
}

@Composable
private fun ProgressElement(progress: Node.Progress) {
    Bar(progress.value, progress.tone)
}

@Composable
private fun MeterElement(meter: Node.Meter) {
    Column(Modifier.widthIn(min = 48.dp), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
        meter.label?.let { Text(it, style = TextScale.SMALL.style, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        Bar(meter.value, meter.tone)
    }
}

@Composable
private fun Bar(value: Double?, tone: Tone) {
    Box(
        Modifier
            .fillMaxWidth()
            .widthIn(min = 40.dp)
            .height(Tokens.Space.xs)
            .clip(CircleShape)
            .background(wash(0.12f))
            .semantics { progressBarRangeInfo = value?.let { ProgressBarRangeInfo(it.toFloat(), 0f..1f) } ?: ProgressBarRangeInfo.Indeterminate },
    ) {
        // Still, and faint, while how far it got is unknown, as on the desktop.
        Box(Modifier.fillMaxWidth(value?.toFloat() ?: 1f).fillMaxHeight().clip(CircleShape).background(tone.fill.copy(alpha = if (value == null) 0.4f else 1f)))
    }
}

/** What the desktop says on hover: here on a long press, and on a tap where a tap does nothing else. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TooltipElement(tooltip: Node.Tooltip, axis: Axis) {
    val state = rememberTooltipState()
    val scope = rememberCoroutineScope()
    val child = tooltip.children.first()
    TooltipBox(
        positionProvider = TooltipDefaults.rememberPlainTooltipPositionProvider(),
        tooltip = { PlainTooltip { Text(tooltip.text) } },
        state = state,
    ) {
        if (interactive(child)) {
            Element(child, axis)
        } else {
            Box(
                Modifier
                    .clip(lookShape(Tokens.Radius.xs))
                    .clickable(onClickLabel = "Show hint", role = Role.Button) { scope.launch { state.show() } }
                    .semantics(mergeDescendants = true) { if (spoken(child).isEmpty()) contentDescription = tooltip.text }
                    .sizeIn(minWidth = Tokens.Size.tapTargetAndroid, minHeight = Tokens.Size.tapTargetAndroid),
                contentAlignment = Alignment.Center,
            ) {
                Element(child, axis)
            }
        }
    }
}
