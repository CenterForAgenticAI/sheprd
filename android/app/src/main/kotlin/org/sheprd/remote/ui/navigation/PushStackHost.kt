package org.sheprd.remote.ui.navigation

import android.animation.ValueAnimator
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.CubicBezierEasing
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.SeekableTransitionState
import androidx.compose.animation.core.rememberTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.slideOutHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.SaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import org.sheprd.remote.ui.design.Tokens

/** How the front screen changed: pushed, popped, or swapped at the same depth (a tab switch). */
enum class PushDirection { FORWARD, BACK, NONE }

/** Material shared axis X, the push and pop between stacked screens. */
object PushMotion {
    // Becomes Tokens.Easing.enter (M3 emphasized decelerate).
    private val enterEasing = CubicBezierEasing(0.05f, 0.7f, 0.1f, 1f)

    // Becomes Tokens.Easing.exit (M3 emphasized accelerate).
    private val exitEasing = CubicBezierEasing(0.3f, 0f, 0.8f, 0.15f)

    // Becomes Tokens.Easing.backProgress: maps the back gesture's progress.
    val backProgressEasing = CubicBezierEasing(0f, 0f, 0f, 1f)

    /** How far the screens travel along the axis. */
    val travel = 30.dp

    // Becomes Tokens.Motion.fadeThrough: the outgoing screen is gone by this share of the motion.
    private const val FADE_THROUGH = 0.35f
    private const val BACK_LEAVING_SCALE = 0.9f
    private const val BACK_BENEATH_SCALE = 1.1f
    private const val CANCEL_MILLIS = 100

    val cancelSpec = tween<Float>(CANCEL_MILLIS)

    /** Deeper means pushed later; an unknown depth counts as the deepest, since it was just popped. */
    fun direction(fromDepth: Int?, toDepth: Int?): PushDirection {
        val from = fromDepth ?: Int.MAX_VALUE
        val to = toDepth ?: Int.MAX_VALUE
        return when {
            to > from -> PushDirection.FORWARD
            to < from -> PushDirection.BACK
            else -> PushDirection.NONE
        }
    }

    /** Whether the system asks for no motion: animator duration scale 0 or Remove animations. */
    fun reduced(): Boolean = !ValueAnimator.areAnimatorsEnabled()

    /**
     * The transition between two stacked screens. [gesture] is a predictive back
     * swipe, which the gesture's progress drives, so it uses linear curves.
     */
    fun transform(
        direction: PushDirection,
        reduceMotion: Boolean,
        gesture: Boolean,
        travelPx: Int,
        rtl: Boolean,
    ): ContentTransform {
        val total = Tokens.Motion.pushMillis
        val fadeOutMillis = (total * FADE_THROUGH).toInt()
        val transform = when {
            direction == PushDirection.NONE -> EnterTransition.None togetherWith ExitTransition.None
            reduceMotion -> fadeIn(tween(total)) togetherWith fadeOut(tween(total))
            gesture ->
                (scaleIn(tween(total, easing = LinearEasing), initialScale = BACK_BENEATH_SCALE) +
                    fadeIn(tween(total - fadeOutMillis, delayMillis = fadeOutMillis, easing = LinearEasing))) togetherWith
                    (scaleOut(tween(total, easing = LinearEasing), targetScale = BACK_LEAVING_SCALE) +
                        fadeOut(tween(fadeOutMillis, easing = LinearEasing)))
            else -> {
                // The incoming screen comes from the end edge going forward, from the start going back.
                val endward = if (rtl) -travelPx else travelPx
                val incoming = if (direction == PushDirection.FORWARD) endward else -endward
                (slideInHorizontally(tween(total, easing = enterEasing)) { incoming } +
                    fadeIn(tween(total - fadeOutMillis, delayMillis = fadeOutMillis, easing = enterEasing))) togetherWith
                    (slideOutHorizontally(tween(total, easing = exitEasing)) { -incoming } +
                        fadeOut(tween(fadeOutMillis, easing = exitEasing)))
            }
        }
        // The deeper screen draws on top, so a back swipe reveals the one beneath.
        transform.targetContentZIndex = if (direction == PushDirection.BACK) -1f else 1f
        return transform
    }
}

/**
 * Shows the last of [stack], pushing and popping between entries with [PushMotion]
 * and driving Back from the predictive back gesture. Each entry's saveable state
 * lives in [stateHolder] under [stateKey], so a screen shown again after the one
 * over it pops comes back as it was left.
 *
 * Back pops while [stack] has more than one entry; [onPop] must then drop the last one.
 * Handlers composed inside the content take precedence, as they are registered later.
 */
@Composable
fun <T : Any> PushStackHost(
    stack: List<T>,
    onPop: () -> Unit,
    stateHolder: SaveableStateHolder,
    stateKey: (T) -> String,
    modifier: Modifier = Modifier,
    label: String = "push_stack",
    content: @Composable (T) -> Unit,
) {
    val front = stack.last()
    val seekable = remember { SeekableTransitionState(front) }
    val transition = rememberTransition(seekable, label = label)
    val scope = rememberCoroutineScope()
    var gesture by remember { mutableStateOf(false) }
    // The depth each entry was last seen at, so a popped one still reads as deeper.
    val depths = remember { HashMap<String, Int>() }
    stack.forEachIndexed { index, entry -> depths[stateKey(entry)] = index }
    val rtl = LocalLayoutDirection.current == LayoutDirection.Rtl
    val travelPx = with(LocalDensity.current) { PushMotion.travel.roundToPx() }

    LaunchedEffect(front) {
        seekable.animateTo(front)
        gesture = false
    }

    PredictiveBackHandler(enabled = stack.size > 1) { progress ->
        val previous = stack[stack.size - 2]
        try {
            progress.collect { event ->
                gesture = true
                seekable.seekTo(PushMotion.backProgressEasing.transform(event.progress), targetState = previous)
            }
            onPop()
        } catch (cancelled: CancellationException) {
            // The swipe was abandoned: settle back on the screen in front, quickly.
            scope.launch {
                seekable.animateTo(front, PushMotion.cancelSpec)
                gesture = false
            }
            throw cancelled
        }
    }

    transition.AnimatedContent(
        modifier = modifier,
        transitionSpec = {
            PushMotion.transform(
                direction = PushMotion.direction(depths[stateKey(initialState)], depths[stateKey(targetState)]),
                reduceMotion = PushMotion.reduced(),
                gesture = gesture,
                travelPx = travelPx,
                rtl = rtl,
            )
        },
        contentKey = stateKey,
    ) { entry ->
        stateHolder.SaveableStateProvider(stateKey(entry)) { content(entry) }
    }
}
