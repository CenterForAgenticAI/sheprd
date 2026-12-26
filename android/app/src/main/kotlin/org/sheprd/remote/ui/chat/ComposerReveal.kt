package org.sheprd.remote.ui.chat

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.tween
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.clearAndSetSemantics
import org.sheprd.model.NextStep
import org.sheprd.model.NextSuggestion
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.rememberReduceMotion

/** The suggestions as shown, kept whole while they fold away. */
internal data class NextCard(
    val offer: NextStep,
    val suggestions: List<NextSuggestion>,
    val asks: Boolean,
    val adding: Boolean,
)

/**
 * Unfolds [content] around the composer while there is a [value], and folds it toward the
 * message field when there is none, still showing the last one but taking no touches
 * and offering nothing to TalkBack.
 */
@Composable
internal fun <T : Any> ComposerReveal(value: T?, content: @Composable (T) -> Unit) {
    val still = rememberReduceMotion()
    var shown by remember { mutableStateOf(value) }
    if (value != null) shown = value
    val folding by rememberUpdatedState(value == null)
    val arriving = tween<Float>(Tokens.Motion.quickMillis, easing = Tokens.Easing.enter)
    val leaving = tween<Float>(Tokens.Motion.leaveMillis, easing = Tokens.Easing.exit)
    AnimatedVisibility(
        visible = value != null,
        enter = if (still) fadeIn(arriving) else fadeIn(arriving) + expandVertically(tween(Tokens.Motion.quickMillis, easing = Tokens.Easing.enter)),
        exit = if (still) fadeOut(leaving) else fadeOut(leaving) + shrinkVertically(tween(Tokens.Motion.quickMillis, easing = Tokens.Easing.standard)),
    ) {
        val gone = if (folding) Modifier.clearAndSetSemantics {} else Modifier
        Box(Modifier.ignoresTouches { folding }.then(gone)) { shown?.let { content(it) } }
    }
}

private fun Modifier.ignoresTouches(ignoring: () -> Boolean) = pointerInput(Unit) {
    awaitPointerEventScope {
        while (true) {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            if (ignoring()) event.changes.forEach { it.consume() }
        }
    }
}

/**
 * Keeps the end of the list in view as the list gets shorter, such as when the keyboard opens.
 * The position moves in the same layout pass as the height, so no frame shows a gap. A list
 * scrolled away from its end stays where it is.
 */
internal fun Modifier.keepsEnd(state: LazyListState): Modifier = composed {
    val last = remember(state) { intArrayOf(0) }
    layout { measurable, constraints ->
        val height = constraints.maxHeight
        val lost = last[0] - height
        last[0] = height
        if (lost > 0) {
            Snapshot.withoutReadObservation {
                if (!state.canScrollForward && state.layoutInfo.totalItemsCount > 0) {
                    state.requestScrollToItem(state.firstVisibleItemIndex, state.firstVisibleItemScrollOffset + lost)
                }
            }
        }
        val placeable = measurable.measure(constraints)
        layout(placeable.width, placeable.height) { placeable.place(0, 0) }
    }
}
