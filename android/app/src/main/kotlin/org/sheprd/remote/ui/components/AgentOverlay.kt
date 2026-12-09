package org.sheprd.remote.ui.components

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.gestures.scrollBy
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.sheprd.model.AgentHighlight
import org.sheprd.remote.data.AgentDriver

/** The settings row an agent's guide points at (`sheprd phone highlight`). */
val LocalAgentHighlight = compositionLocalOf<AgentHighlight?> { null }

private val HighlightTint = Color(0xFFFF9500)

/**
 * [content], tinted and scrolled into view while an agent's guide points
 * at [target], as iOS's `agentHighlight` does.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
fun AgentHighlighted(target: AgentHighlight, content: @Composable () -> Unit) {
    val on = LocalAgentHighlight.current == target
    val requester = remember { BringIntoViewRequester() }
    val shown by animateFloatAsState(if (on) 1f else 0f, tween(200), label = "agent_highlight")
    LaunchedEffect(on) {
        if (!on) return@LaunchedEffect
        // Let a page just opened lay out before scrolling.
        delay(120)
        requester.bringIntoView()
    }
    Box(
        modifier = Modifier
            .bringIntoViewRequester(requester)
            .then(if (on) Modifier.semantics { contentDescription = "Highlighted by an agent" } else Modifier)
            .drawWithContent {
                drawContent()
                if (shown > 0f) {
                    val radius = CornerRadius(16.dp.toPx())
                    drawRoundRect(HighlightTint.copy(alpha = 0.18f * shown), cornerRadius = radius)
                    drawRoundRect(HighlightTint.copy(alpha = 0.9f * shown), cornerRadius = radius, style = Stroke(2.dp.toPx()))
                }
            },
    ) { content() }
}

/**
 * Scrolls [listState] until the item [keyOf] names for the highlighted row
 * is laid out, so [AgentHighlighted] can bring the row itself into view: a
 * lazy list composes only the items on screen, and one further down could
 * not ask to be shown. Starts from the top, as the item may be above.
 */
@Composable
fun AgentHighlightScroll(listState: LazyListState, keyOf: (AgentHighlight) -> Any?) {
    val target = LocalAgentHighlight.current
    val key = target?.let(keyOf)
    LaunchedEffect(target, key) {
        key ?: return@LaunchedEffect
        fun laidOut() = listState.layoutInfo.visibleItemsInfo.any { it.key == key }
        if (laidOut()) return@LaunchedEffect
        listState.scrollToItem(0)
        // Bounded, in case the list changes while scrolling.
        repeat(MAX_SCROLL_STEPS) {
            if (laidOut() || !listState.canScrollForward) return@LaunchedEffect
            val info = listState.layoutInfo
            val step = (info.viewportEndOffset - info.viewportStartOffset) * 0.8f
            listState.scrollBy(step.coerceAtLeast(1f))
        }
    }
}

private const val MAX_SCROLL_STEPS = 40

/**
 * A passing card along the top saying what an agent showed or opened. It
 * goes by itself; a tap opens the asking agent's chat when it named one.
 */
@Composable
fun AgentBannerCard(banner: AgentDriver.Banner, onOpen: () -> Unit, onDismiss: () -> Unit, modifier: Modifier = Modifier) {
    LaunchedEffect(banner.id) {
        delay(banner.shownMs)
        onDismiss()
    }
    Surface(
        modifier = modifier
            .statusBarsPadding()
            .padding(horizontal = 12.dp, vertical = 4.dp)
            .fillMaxWidth()
            .clickable { if (banner.from != null) onOpen() else onDismiss() },
        shape = RoundedCornerShape(22.dp),
        color = MaterialTheme.colorScheme.surfaceContainerHighest,
        tonalElevation = 6.dp,
        shadowElevation = 8.dp,
    ) {
        BannerContent(banner, onOpen, onDismiss)
    }
}

/**
 * An agent's guide: a bar above the app, which it is pushed below, until
 * the agent clears it or the person dismisses it.
 */
@Composable
fun AgentGuideBar(guide: AgentDriver.Banner, onOpen: () -> Unit, onDismiss: () -> Unit) {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceContainer)
            .statusBarsPadding(),
    ) {
        BannerContent(guide, onOpen, onDismiss)
        HorizontalDivider()
    }
}

@Composable
private fun BannerContent(banner: AgentDriver.Banner, onOpen: () -> Unit, onDismiss: () -> Unit) {
    Row(
        modifier = Modifier.padding(start = 12.dp, end = 4.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Box(
            modifier = Modifier
                .size(34.dp)
                .background(MaterialTheme.colorScheme.primary, CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                if (banner.note) Icons.Rounded.AutoAwesome else Icons.AutoMirrored.Rounded.OpenInNew,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onPrimary,
                modifier = Modifier.size(18.dp),
            )
        }
        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            if (banner.note) {
                Text(
                    "${banner.computer} · Agent",
                    style = MaterialTheme.typography.labelMedium,
                    fontWeight = FontWeight.SemiBold,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                banner.text,
                style = MaterialTheme.typography.bodyMedium,
                maxLines = if (banner.note) 3 else 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (banner.from != null) {
                FilledTonalButton(onClick = onOpen, modifier = Modifier.padding(top = 4.dp).heightIn(min = 36.dp)) {
                    Text("Open chat")
                    Icon(Icons.Rounded.ChevronRight, contentDescription = null, modifier = Modifier.size(18.dp))
                }
            }
        }
        IconButton(onClick = onDismiss) {
            Icon(Icons.Rounded.Close, contentDescription = "Dismiss", modifier = Modifier.size(18.dp))
        }
    }
}
