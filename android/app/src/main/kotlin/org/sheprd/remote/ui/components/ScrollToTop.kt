package org.sheprd.remote.ui.components

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.KeyboardArrowUp
import androidx.compose.material3.FloatingActionButtonDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SmallFloatingActionButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

/**
 * Smoothly scrolls a [LazyListState] back to the top. For deep scroll positions, jumps close to
 * the top before animating so long lists settle quickly rather than crawling for seconds.
 */
suspend fun LazyListState.smoothScrollToTop() {
    if (firstVisibleItemIndex == 0 && firstVisibleItemScrollOffset == 0) return
    if (firstVisibleItemIndex > 15) {
        scrollToItem(15)
    }
    animateScrollToItem(0)
}

/**
 * Observes a monotonically increasing [trigger] (such as re-tapping an active bottom-nav tab) and
 * scrolls [listState] back to the top whenever [trigger] changes after initial composition.
 */
@Composable
fun ScrollToTopEffect(
    trigger: Int,
    listState: LazyListState,
) {
    var lastHandled by remember { mutableIntStateOf(trigger) }
    LaunchedEffect(trigger) {
        if (trigger != lastHandled) {
            lastHandled = trigger
            listState.smoothScrollToTop()
        }
    }
}

/**
 * Compact Material 3 tonal scroll-to-top button that fades in once [listState] has scrolled past
 * [visibleThreshold] items.
 */
@Composable
fun ScrollToTopFab(
    listState: LazyListState,
    modifier: Modifier = Modifier,
    visibleThreshold: Int = 4,
) {
    val scope = rememberCoroutineScope()
    val visible by remember(listState, visibleThreshold) {
        derivedStateOf { listState.firstVisibleItemIndex >= visibleThreshold }
    }

    AnimatedVisibility(
        visible = visible,
        enter = fadeIn(tween(150)) + scaleIn(tween(150), initialScale = 0.85f),
        exit = fadeOut(tween(120)) + scaleOut(tween(120), targetScale = 0.85f),
        modifier = modifier,
    ) {
        SmallFloatingActionButton(
            onClick = { scope.launch { listState.smoothScrollToTop() } },
            shape = CircleShape,
            containerColor = MaterialTheme.colorScheme.secondaryContainer,
            contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
            elevation = FloatingActionButtonDefaults.elevation(
                defaultElevation = 3.dp,
                pressedElevation = 6.dp,
            ),
        ) {
            Icon(
                imageVector = Icons.Rounded.KeyboardArrowUp,
                contentDescription = "Scroll to top",
            )
        }
    }
}
