package org.sheprd.remote.ui.chat.component

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.sheprd.luau.Align
import org.sheprd.luau.Look
import org.sheprd.luau.Node
import org.sheprd.luau.TextScale
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.theme.LocalCodeFontFamily

/**
 * A card in one of four looks, which everything inside follows: `quiet` has
 * no frame, `card` a border with a title bar and a footer, `tiles` a fill
 * under each part, and `instrument` square lines around dense code text.
 */
@Composable
internal fun CardElement(card: Node.Card) {
    CompositionLocalProvider(LocalLook provides card.look) {
        when (card.look) {
            Look.QUIET -> Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                CardTitle(card)
                card.children.forEachIndexed { index, child -> key(index) { Element(child) } }
                CardFooter(card)
            }
            Look.CARD -> Framed(card)
            Look.TILES -> Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                CardTitle(card)
                card.children.forEachIndexed { index, child ->
                    key(index) {
                        if (tiledItself(child)) Element(child) else Tile(if (child is Node.Table) 0.dp else Tokens.Space.l) { Element(child) }
                    }
                }
                if (card.footer.isNotEmpty()) Tile(Tokens.Space.m) { CardFooter(card) }
            }
            Look.INSTRUMENT -> Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                CardTitle(card)
                if (card.children.isNotEmpty()) Column(Modifier.fillMaxWidth().border(1.dp, lineColor)) { CardBody(card) }
                CardFooter(card)
            }
        }
    }
}

@Composable
private fun Framed(card: Node.Card) {
    val shape = RoundedCornerShape(Tokens.Radius.md)
    val bar = MaterialTheme.colorScheme.surfaceContainer
    Column(
        Modifier
            .fillMaxWidth()
            .clip(shape)
            .background(MaterialTheme.colorScheme.surface)
            .border(1.dp, lineColor, shape),
    ) {
        if (card.title != null || card.icon != null) {
            Box(Modifier.fillMaxWidth().background(bar).padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.m + Tokens.Space.xxs)) { CardTitle(card) }
            HorizontalDivider(color = lineColor)
        }
        CardBody(card)
        if (card.footer.isNotEmpty()) {
            HorizontalDivider(color = lineColor)
            Box(Modifier.fillMaxWidth().background(bar).padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.m)) { CardFooter(card) }
        }
    }
}

@Composable
private fun CardTitle(card: Node.Card) {
    if (card.title == null && card.icon == null) return
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
        card.icon?.let { IconElement(it, MaterialTheme.colorScheme.primary) }
        card.title?.let { title ->
            val role = if (card.look == Look.QUIET) MaterialTheme.typography.titleMedium else MaterialTheme.typography.titleSmall
            Text(title, style = role.looked, fontWeight = FontWeight.SemiBold, modifier = Modifier.semantics { heading() })
        }
    }
}

/** A framed card's parts: a table runs edge to edge, and the rest keeps off the frame. */
@Composable
private fun CardBody(card: Node.Card) {
    val dense = card.look == Look.INSTRUMENT
    card.children.forEachIndexed { index, child ->
        key(index) {
            if (child is Node.Table) {
                if (index > 0) HorizontalDivider(color = lineColor)
                Element(child)
            } else {
                Box(
                    Modifier
                        .fillMaxWidth()
                        .padding(horizontal = card.look.inset, vertical = if (dense) Tokens.Space.s else Tokens.Space.m),
                ) { Element(child) }
            }
        }
    }
}

/** Fields take a line of their own; selects and buttons share the next, at the trailing edge. */
@Composable
private fun CardFooter(card: Node.Card) {
    if (card.footer.isEmpty()) return
    val (fields, others) = card.footer.indices.partition { grows(card.footer[it]) }
    Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
        fields.forEach { index -> key(index) { Element(card.footer[index]) } }
        if (others.isNotEmpty()) {
            Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
                ElementRow(others.map { Fit.NATURAL }, Tokens.Space.m, Align.CENTER) {
                    others.forEach { index -> key(index) { Element(card.footer[index], Axis.ROW) } }
                }
            }
        }
    }
}

@Composable
private fun Tile(inset: Dp, content: @Composable () -> Unit) {
    Box(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(Tokens.Radius.md))
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .padding(inset),
    ) { content() }
}

/** What a tiled card sets straight on its own ground: titles, tabs, and metrics, which are tiles themselves. */
private fun tiledItself(node: Node): Boolean = when (node) {
    is Node.Card, Node.Divider, is Node.Metric, is Node.Tabs, is Node.Text -> true
    is Node.Row -> node.children.any { it is Node.Metric }
    else -> false
}

@Composable
internal fun MetricElement(metric: Node.Metric) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    val read = Modifier.semantics(mergeDescendants = true) {}
    if (LocalLook.current == Look.TILES) {
        Column(
            read
                .fillMaxWidth()
                .clip(RoundedCornerShape(Tokens.Radius.md))
                .background(MaterialTheme.colorScheme.surfaceContainer)
                .padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.m),
        ) {
            Text(metric.value, color = metric.tone.ink, style = MaterialTheme.typography.headlineMedium)
            Text(metric.label, color = quiet, style = TextScale.NORMAL.style)
        }
    } else {
        Row(read, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
            Text(metric.value, color = metric.tone.ink, style = TextScale.NORMAL.style, fontWeight = FontWeight.SemiBold, modifier = Modifier.alignByBaseline())
            Text(metric.label, color = quiet, style = TextScale.NORMAL.style, modifier = Modifier.alignByBaseline())
        }
    }
}

/** Code with a button that copies it, and its language as a caption. */
@Composable
internal fun CodeElement(text: String, language: String?) {
    val context = LocalContext.current
    var copied by remember { mutableStateOf(false) }
    LaunchedEffect(copied) {
        if (copied) {
            delay(COPIED_MILLIS)
            copied = false
        }
    }
    Row(
        Modifier
            .fillMaxWidth()
            .clip(lookShape(Tokens.Radius.sm))
            .background(wash(0.06f)),
    ) {
        Column(Modifier.weight(1f).padding(Tokens.Space.l), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
            language?.let { Text(it, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            SelectionContainer {
                Text(
                    text.trimEnd(),
                    style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.Normal, fontFamily = LocalCodeFontFamily.current),
                    softWrap = false,
                    modifier = Modifier.horizontalScroll(rememberScrollState()),
                )
            }
        }
        IconButton(
            onClick = {
                context.copyText(text)
                copied = true
            },
        ) {
            Icon(
                if (copied) Icons.Rounded.Check else Icons.Rounded.ContentCopy,
                contentDescription = if (copied) "Copied" else "Copy code",
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(Tokens.Icon.sm),
            )
        }
    }
}

private const val COPIED_MILLIS = 1_500L

private fun Context.copyText(text: String) {
    val clipboard = getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    clipboard?.setPrimaryClip(ClipData.newPlainText("Code", text))
}
