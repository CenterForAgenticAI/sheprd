package org.sheprd.remote.ui.components

import androidx.compose.animation.core.animate
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** One button a row's swipe reveals. */
data class SwipeAction(
    val label: String,
    val icon: ImageVector,
    val color: Color,
    val contentColor: Color = Color.White,
    val onClick: () -> Unit,
)

private val SwipeButtonWidth = 76.dp

/**
 * A row that slides sideways to show buttons behind it, as iOS lists do:
 * pulled right it shows [leading], pulled left [trailing]. A short pull
 * opens the buttons, a long one fires the edge's first button, and a tap
 * on the open row shuts it. TalkBack offers the same buttons as actions.
 */
@Composable
fun SwipeActionsRow(
    leading: List<SwipeAction>,
    trailing: List<SwipeAction>,
    shape: Shape,
    modifier: Modifier = Modifier,
    content: @Composable (actionsModifier: Modifier) -> Unit,
) {
    val density = LocalDensity.current
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val buttonPx = with(density) { SwipeButtonWidth.toPx() }
    val leadingWidth = buttonPx * leading.size
    val trailingWidth = buttonPx * trailing.size
    var rowWidth by remember { mutableIntStateOf(0) }
    var offset by remember { mutableFloatStateOf(0f) }
    var pastFullSwipe by remember { mutableFloatStateOf(0f) }

    // One settle animation at a time; a new drag or settle stops the last
    // one so it never pulls the row away from the finger.
    val settling = remember { mutableStateOf<Job?>(null) }

    fun settleTo(target: Float, velocity: Float = 0f) {
        settling.value?.cancel()
        settling.value = scope.launch {
            animate(offset, target, velocity, spring(dampingRatio = 0.9f, stiffness = 600f)) { value, _ -> offset = value }
        }
    }

    fun fire(action: SwipeAction) {
        action.onClick()
        settleTo(0f)
    }

    val dragState = rememberDraggableState { delta ->
        offset = SwipeSettle.clamp(offset + delta, leadingWidth, trailingWidth, rowWidth.toFloat())
        val full = rowWidth * SwipeSettle.FULL_SWIPE_FRACTION
        val side = when {
            leading.isNotEmpty() && offset >= full -> 1f
            trailing.isNotEmpty() && -offset >= full -> -1f
            else -> 0f
        }
        if (side != pastFullSwipe) {
            if (side != 0f) haptics.performHapticFeedback(HapticFeedbackType.LongPress)
            pastFullSwipe = side
        }
    }

    Box(
        modifier = modifier
            .onSizeChanged { rowWidth = it.width }
            .clip(shape)
            .draggable(
                state = dragState,
                orientation = Orientation.Horizontal,
                enabled = leading.isNotEmpty() || trailing.isNotEmpty(),
                onDragStarted = { settling.value?.cancel() },
                onDragStopped = { velocity ->
                    pastFullSwipe = 0f
                    when (SwipeSettle.outcome(offset, velocity, leadingWidth, trailingWidth, rowWidth.toFloat())) {
                        SwipeSettle.Outcome.Closed -> settleTo(0f, velocity)
                        SwipeSettle.Outcome.OpenLeading -> settleTo(leadingWidth, velocity)
                        SwipeSettle.Outcome.OpenTrailing -> settleTo(-trailingWidth, velocity)
                        SwipeSettle.Outcome.FireLeading -> fire(leading.first())
                        SwipeSettle.Outcome.FireTrailing -> fire(trailing.first())
                    }
                },
            ),
    ) {
        if (offset > 0f) {
            SwipeButtons(
                actions = leading,
                exposedPx = offset,
                buttonsPx = leadingWidth,
                onClick = ::fire,
                modifier = Modifier.matchParentSize(),
                alignment = Alignment.CenterStart,
            )
        } else if (offset < 0f) {
            SwipeButtons(
                actions = trailing,
                exposedPx = -offset,
                buttonsPx = trailingWidth,
                onClick = ::fire,
                modifier = Modifier.matchParentSize(),
                alignment = Alignment.CenterEnd,
            )
        }
        Box(Modifier.offset { IntOffset(offset.roundToInt(), 0) }) {
            // The actions go on the row's own node, beside its text and
            // click, so TalkBack offers them on the named row.
            content(
                Modifier.semantics {
                    customActions = (leading + trailing).map { action ->
                        CustomAccessibilityAction(action.label) { action.onClick(); true }
                    }
                },
            )
            if (offset != 0f) {
                // While open, a tap anywhere on the row shuts it instead
                // of opening the agent, as on iOS.
                Box(
                    Modifier
                        .matchParentSize()
                        .clickable(
                            interactionSource = remember { MutableInteractionSource() },
                            indication = null,
                            onClickLabel = "Hide actions",
                        ) { settleTo(0f) },
                )
            }
        }
    }
}

/**
 * The buttons on one side, filling the gap the row left. The edge's first
 * button grows to take a pull past the buttons, the others keep their width.
 */
@Composable
private fun SwipeButtons(
    actions: List<SwipeAction>,
    exposedPx: Float,
    buttonsPx: Float,
    onClick: (SwipeAction) -> Unit,
    alignment: Alignment,
    modifier: Modifier = Modifier,
) {
    if (actions.isEmpty()) return
    val density = LocalDensity.current
    val scale = if (buttonsPx > 0f) (exposedPx / buttonsPx).coerceAtMost(1f) else 0f
    val exposed = with(density) { exposedPx.toDp() }
    val otherWidth = SwipeButtonWidth * scale
    Box(modifier, contentAlignment = alignment) {
        Row(Modifier.width(exposed).fillMaxHeight()) {
            // The leading edge's first button sits at the far left, the
            // trailing edge's at the far right, as on iOS.
            val ordered = if (alignment == Alignment.CenterEnd) actions.reversed() else actions
            val edge = if (alignment == Alignment.CenterEnd) ordered.last() else ordered.first()
            ordered.forEach { action ->
                SwipeButton(
                    action = action,
                    onClick = { onClick(action) },
                    modifier = if (action === edge) Modifier.weight(1f) else Modifier.width(otherWidth),
                )
            }
        }
    }
}

@Composable
private fun SwipeButton(action: SwipeAction, onClick: () -> Unit, modifier: Modifier) {
    Column(
        modifier = modifier
            .fillMaxHeight()
            .background(action.color)
            .clickable(onClick = onClick)
            .padding(horizontal = 4.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Icon(action.icon, contentDescription = null, tint = action.contentColor, modifier = Modifier.size(22.dp))
        Text(
            text = action.label,
            color = action.contentColor,
            style = MaterialTheme.typography.labelSmall,
            maxLines = 1,
            overflow = TextOverflow.Clip,
        )
    }
}
