package org.sheprd.remote.ui.chat.component

import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Extension
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.sheprd.luau.Node
import org.sheprd.luau.Shown
import org.sheprd.luau.Tone
import org.sheprd.luau.oneLine
import org.sheprd.remote.ui.design.ButtonRole
import org.sheprd.remote.ui.design.SheprdButton
import org.sheprd.remote.ui.design.Tokens

/** Characters of a component's error shown; the rest is cut. */
private const val MAX_ERROR = 600

/** The pause in a message still being written before its component runs. */
private const val SETTLE_MILLIS = 500L

/** How long an answer may take before the card says it is working. */
private const val SLOW_MILLIS = 150L

/**
 * An agent's component in its message: what it draws, or [code] and a
 * button to run it. [store] keeps it running at [key] while this scrolls
 * away, and starts it over when [source] changes. While the message is
 * still being written ([settling]) it waits for a pause first.
 */
@Composable
internal fun ComponentFenceCard(
    store: ComponentStore,
    key: ComponentKey,
    source: String,
    onOpenLink: (String) -> Unit,
    settling: Boolean = false,
    code: @Composable () -> Unit,
) {
    LaunchedEffect(store, key, source) {
        if (settling && store.slot(key, source) == null) delay(SETTLE_MILLIS)
        store.show(key, source)
    }
    val slot = store.slot(key, source)
    if (slot?.showsCode == true) {
        Column {
            code()
            Trailing("Run component") { slot.showsCode = false }
        }
        return
    }
    val shown = slot?.shown ?: Shown.Starting
    val showCode: () -> Unit = { slot?.showsCode = true }
    val body: @Composable () -> Unit = {
        if (slot != null) Body(store, key, slot, shown, onOpenLink) else Note("Starting…")
    }
    // A card frames itself, so its switch to the code sits under it.
    if ((shown as? Shown.Drawn)?.tree is Node.Card) {
        Column {
            body()
            Trailing("Show code", showCode)
        }
        return
    }
    Column(
        Modifier
            .fillMaxWidth()
            .border(1.dp, lineColor, RoundedCornerShape(Tokens.Radius.md))
            .padding(start = Tokens.Space.l, end = Tokens.Space.xs, bottom = Tokens.Space.l),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
            val quiet = MaterialTheme.colorScheme.onSurfaceVariant
            Icon(Icons.Rounded.Extension, contentDescription = null, tint = quiet, modifier = Modifier.size(Tokens.Icon.sm))
            Text("Component", style = MaterialTheme.typography.labelMedium, color = quiet, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
            SheprdButton("Show code", onClick = showCode, role = ButtonRole.QUIET)
        }
        Box(Modifier.padding(end = Tokens.Space.m)) { body() }
    }
}

@Composable
private fun Trailing(label: String, onClick: () -> Unit) {
    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.CenterEnd) {
        SheprdButton(label, onClick = onClick, role = ButtonRole.QUIET)
    }
}

@Composable
private fun Body(store: ComponentStore, key: ComponentKey, slot: ComponentSlot, shown: Shown, onOpenLink: (String) -> Unit) {
    when (shown) {
        Shown.Starting -> Note("Starting…")
        is Shown.Drawn -> {
            val open by rememberUpdatedState(onOpenLink)
            val actions = remember(store, key, slot) { ComponentActions(slot, send = { store.send(key, it) }, open = { open(it) }, run = { store.run(key, it) }) }
            Box {
                CompositionLocalProvider(LocalComponentActions provides actions) { shown.tree?.let { Element(it) } }
                Working(slot.busy, Modifier.align(Alignment.TopCenter))
            }
        }
        is Shown.Failed -> Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
            Note("The component stopped: ${oneLine(shown.error, MAX_ERROR)}", Tone.DANGER.ink)
            RunAgain(store, key)
        }
        Shown.Paused -> Column(verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
            Note("Paused to make room for other components")
            RunAgain(store, key)
        }
    }
}

/** A bar over a component whose answer is late; most answer within a frame. */
@Composable
private fun Working(busy: Boolean, modifier: Modifier) {
    var late by remember { mutableStateOf(false) }
    LaunchedEffect(busy) {
        late = false
        if (busy) {
            delay(SLOW_MILLIS)
            late = true
        }
    }
    if (late) LinearProgressIndicator(modifier.fillMaxWidth())
}

@Composable
private fun RunAgain(store: ComponentStore, key: ComponentKey) {
    SheprdButton("Run again", onClick = { store.restart(key) }, role = ButtonRole.SECONDARY)
}

@Composable
private fun Note(text: String, color: Color = MaterialTheme.colorScheme.onSurfaceVariant) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = color)
}
