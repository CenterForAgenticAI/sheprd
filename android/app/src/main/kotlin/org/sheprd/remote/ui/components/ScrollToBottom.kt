package org.sheprd.remote.ui.components

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material3.FloatingActionButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SmallFloatingActionButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

/**
 * Pixels of content below the viewport's end, or null when the last item is not laid out yet
 * (the list is at least one item away from its end).
 */
internal fun pixelsBelowViewport(
    lastVisibleIndex: Int,
    totalItems: Int,
    lastVisibleEnd: Int,
    viewportEnd: Int,
): Int? = when {
    totalItems == 0 -> 0
    lastVisibleIndex < totalItems - 1 -> null
    else -> (lastVisibleEnd - viewportEnd).coerceAtLeast(0)
}

/**
 * Estimated pixels of content below the viewport's end: the last visible item's hidden tail plus
 * [averageItemSize] for each item not laid out yet. Short trailing rows (a turn footer) then count
 * as short instead of infinitely far away.
 */
internal fun estimatedPixelsBelowViewport(
    lastVisibleIndex: Int,
    totalItems: Int,
    lastVisibleEnd: Int,
    viewportEnd: Int,
    averageItemSize: Int,
): Int {
    if (totalItems == 0) return 0
    val unseenItems = (totalItems - 1 - lastVisibleIndex).coerceAtLeast(0).toLong()
    val estimate = (lastVisibleEnd - viewportEnd).coerceAtLeast(0) + unseenItems * averageItemSize.coerceAtLeast(0)
    return estimate.coerceAtMost(Int.MAX_VALUE.toLong()).toInt()
}

private fun LazyListState.estimatedPixelsBelowViewport(): Int {
    val info = layoutInfo
    val visible = info.visibleItemsInfo
    val last = visible.lastOrNull() ?: return 0
    return estimatedPixelsBelowViewport(
        lastVisibleIndex = last.index,
        totalItems = info.totalItemsCount,
        lastVisibleEnd = last.offset + last.size,
        viewportEnd = info.viewportEndOffset - info.afterContentPadding,
        averageItemSize = visible.sumOf { it.size + info.mainAxisItemSpacing } / visible.size,
    )
}

private fun LazyListState.pixelsBelowViewport(): Int? {
    val info = layoutInfo
    val last = info.visibleItemsInfo.lastOrNull() ?: return 0
    return pixelsBelowViewport(
        lastVisibleIndex = last.index,
        totalItems = info.totalItemsCount,
        lastVisibleEnd = last.offset + last.size,
        viewportEnd = info.viewportEndOffset - info.afterContentPadding,
    )
}

/**
 * Smoothly scrolls a [LazyListState] to the very end, including the tail of a tall last item.
 * Long jumps land a few items short first so they settle quickly instead of crawling.
 */
suspend fun LazyListState.smoothScrollToBottom() {
    val last = layoutInfo.totalItemsCount - 1
    if (last < 0) return
    val lastVisible = layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
    if (last - lastVisible > 15) scrollToItem(last - 15)
    if (pixelsBelowViewport() == null) animateScrollToItem(last)
    val remaining = pixelsBelowViewport() ?: return
    if (remaining > 0) animateScrollBy(remaining.toFloat())
}

/**
 * Compact tonal jump-to-latest button (iOS `ChatJumpButtonOverlay`): fades in once the list is
 * more than [threshold] above its end and scrolls back to the end when tapped.
 */
@Composable
fun JumpToLatestFab(
    listState: LazyListState,
    modifier: Modifier = Modifier,
    threshold: Dp = 240.dp,
) {
    val scope = rememberCoroutineScope()
    val thresholdPx = with(LocalDensity.current) { threshold.roundToPx() }
    val visible by remember(listState, thresholdPx) {
        derivedStateOf { listState.estimatedPixelsBelowViewport() > thresholdPx }
    }

    AnimatedVisibility(
        visible = visible,
        enter = fadeIn(tween(150)) + scaleIn(tween(150), initialScale = 0.85f),
        exit = fadeOut(tween(120)) + scaleOut(tween(120), targetScale = 0.85f),
        modifier = modifier,
    ) {
        SmallFloatingActionButton(
            onClick = { scope.launch { listState.smoothScrollToBottom() } },
            shape = CircleShape,
            containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
            contentColor = MaterialTheme.colorScheme.onSurface,
            elevation = FloatingActionButtonDefaults.loweredElevation(),
        ) {
            Icon(Icons.Rounded.ArrowDownward, contentDescription = "Jump to the latest")
        }
    }
}
