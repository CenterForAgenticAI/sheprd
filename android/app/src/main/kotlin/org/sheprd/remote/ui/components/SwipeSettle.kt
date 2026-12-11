package org.sheprd.remote.ui.components

import kotlin.math.abs

/**
 * Where a swiped row comes to rest when the finger lifts, as iOS list
 * swipes do: open on the side it was pulled past half its buttons (or
 * flung toward), shut otherwise, and the edge's first action fires when
 * it was pulled most of the row's width.
 *
 * Offsets are in pixels, positive when the row slides right and shows
 * its leading buttons.
 */
internal object SwipeSettle {
    /** Speed in px/s past which a fling decides the side by itself. */
    const val FLING_VELOCITY = 1200f

    /** Share of the row's width past which a pull fires the edge action. */
    const val FULL_SWIPE_FRACTION = 0.6f

    sealed interface Outcome {
        data object Closed : Outcome
        data object OpenLeading : Outcome
        data object OpenTrailing : Outcome
        data object FireLeading : Outcome
        data object FireTrailing : Outcome
    }

    fun outcome(
        offset: Float,
        velocity: Float,
        leadingWidth: Float,
        trailingWidth: Float,
        rowWidth: Float,
    ): Outcome {
        val fullSwipe = rowWidth * FULL_SWIPE_FRACTION
        if (rowWidth > 0f) {
            if (leadingWidth > 0f && offset >= fullSwipe) return Outcome.FireLeading
            if (trailingWidth > 0f && -offset >= fullSwipe) return Outcome.FireTrailing
        }
        if (offset > 0f && leadingWidth > 0f) {
            return when {
                velocity <= -FLING_VELOCITY -> Outcome.Closed
                velocity >= FLING_VELOCITY || offset >= leadingWidth / 2f -> Outcome.OpenLeading
                else -> Outcome.Closed
            }
        }
        if (offset < 0f && trailingWidth > 0f) {
            return when {
                velocity >= FLING_VELOCITY -> Outcome.Closed
                velocity <= -FLING_VELOCITY || abs(offset) >= trailingWidth / 2f -> Outcome.OpenTrailing
                else -> Outcome.Closed
            }
        }
        return Outcome.Closed
    }

    /**
     * Clamps a drag to the sides that have buttons. Past the buttons the
     * row follows the finger up to the full width, so a long pull can
     * reach the full-swipe point.
     */
    fun clamp(offset: Float, leadingWidth: Float, trailingWidth: Float, rowWidth: Float): Float {
        val maxRight = if (leadingWidth > 0f) maxOf(leadingWidth, rowWidth) else 0f
        val maxLeft = if (trailingWidth > 0f) maxOf(trailingWidth, rowWidth) else 0f
        return offset.coerceIn(-maxLeft, maxRight)
    }
}
