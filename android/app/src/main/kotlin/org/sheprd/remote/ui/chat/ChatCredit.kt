package org.sheprd.remote.ui.chat

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import org.sheprd.model.ChatCredit
import org.sheprd.model.CreditFactor
import org.sheprd.model.CreditSuggestion
import org.sheprd.remote.ui.design.ButtonRole
import org.sheprd.remote.ui.design.Pill
import org.sheprd.remote.ui.design.PillStyle
import org.sheprd.remote.ui.design.SheprdButton
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current

/** One row below the composer. Keep the bars stationary while scrubbing. */
@Composable
internal fun ChatCreditLine(credit: ChatCredit, modifier: Modifier = Modifier) {
    val line = credit.line
    val pace = credit.pace
    val day = credit.displayDay
    if (line.isEmpty() && pace == null && day == null) return
    // Amounts can refresh mid-drag. Only a new clock range invalidates the index.
    val rangeEnd = day?.hours?.last()?.start
    var selected by remember(rangeEnd) { mutableStateOf<Int?>(null) }
    val style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum")
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.xs)
            .clearAndSetSemantics {
                contentDescription = credit.hint
                if (day != null) {
                    val index = selected
                    if (index != null) stateDescription = day.label(index)
                    customActions = buildList {
                        fun action(label: String, target: Int?) {
                            add(CustomAccessibilityAction(label) {
                                selected = target
                                true
                            })
                        }
                        val previous = (index ?: day.hours.size) - 1
                        val next = (index ?: -1) + 1
                        if (previous in day.hours.indices) action("Previous hour", previous)
                        if (next in day.hours.indices) action("Next hour", next)
                        if (index != null) action("Show 24-hour total", null)
                    }
                }
            },
    ) {
        if (day != null) {
            val heights = remember(day) { day.heights }
            val accent = MaterialTheme.colorScheme.primary
            val muted = MaterialTheme.colorScheme.outline
            Canvas(
                Modifier.width(Tokens.Space.xs * heights.size).height(Tokens.Space.xl)
                    .testTag("credit-hours")
                    .pointerInput(rangeEnd) {
                        val count = heights.size
                        fun hour(x: Float) = (x / size.width * count).toInt().coerceIn(0, count - 1)
                        awaitEachGesture {
                            val down = awaitFirstDown()
                            selected = hour(down.position.x)
                            try {
                                while (true) {
                                    val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: break
                                    if (!change.pressed || change.isConsumed) break
                                    selected = hour(change.position.x)
                                    change.consume()
                                }
                            } finally {
                                selected = null
                            }
                        }
                    },
            ) {
                val slot = size.width / heights.size
                val gap = slot / 4
                heights.forEachIndexed { index, fraction ->
                    val height = (size.height * fraction).coerceAtLeast(gap)
                    val color = if (index == (selected ?: heights.lastIndex)) accent else muted
                    drawRoundRect(color, Offset(index * slot, size.height - height), Size(slot - gap, height), CornerRadius(gap / 2))
                }
            }
        }
        val mutedText = MaterialTheme.colorScheme.onSurfaceVariant
        val paceColor = when {
            pace?.exhausted == true -> Tokens.ToneInk.attention.current
            pace?.runsOut != null -> Tokens.ToneInk.waiting.current
            else -> mutedText
        }
        BoxWithConstraints(Modifier.weight(1f)) {
            val measurer = rememberTextMeasurer()
            fun summary(spend: String) = buildAnnotatedString {
                append(spend)
                if (pace != null) {
                    if (spend.isNotEmpty()) append(" · ")
                    withStyle(SpanStyle(color = paceColor)) { append(pace.line) }
                }
            }
            val text = when {
                day == null && pace == null -> summary(line)
                day != null && selected != null -> buildAnnotatedString { append(day.label(selected)) }
                else -> {
                    val shorter = day?.label(null) ?: credit.copy(chat = null).line
                    listOf(summary(line), summary(shorter)).firstOrNull {
                        measurer.measure(it, style, softWrap = false).size.width <= constraints.maxWidth
                    } ?: if (day == null) summary("") else buildAnnotatedString { append(shorter) }
                }
            }
            Text(
                text,
                style = style,
                color = if (selected == null) mutedText else MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/**
 * A lighter or stronger model for the draft, above the composer, with a quiet
 * button that switches to it. Nothing switches unless the person taps it.
 */
@Composable
internal fun ChatCreditSuggestion(suggestion: CreditSuggestion, onUse: () -> Unit, modifier: Modifier = Modifier) {
    Row(
        modifier = modifier.fillMaxWidth().padding(start = Tokens.Space.l),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s),
    ) {
        Text(
            suggestion.text,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.weight(1f),
        )
        SheprdButton(suggestion.action, onClick = onUse, role = ButtonRole.QUIET)
    }
}

/**
 * A choice's credit against the current one, such as `~0.4×`: the ready tone
 * with a down arrow when cheaper, the waiting tone with an up arrow when dearer.
 */
@Composable
internal fun CreditFactorPill(factor: String, modifier: Modifier = Modifier) {
    val spoken = Modifier.clearAndSetSemantics { contentDescription = CreditFactor.spoken(factor) }
    when (CreditFactor.tone(factor)) {
        CreditFactor.Tone.CHEAPER -> Pill(
            factor,
            modifier.then(spoken),
            tone = Tokens.Tone.ready.current,
            icon = Icons.Rounded.ArrowDownward,
            toneInk = Tokens.ToneInk.ready.current,
        )
        CreditFactor.Tone.DEARER -> Pill(
            factor,
            modifier.then(spoken),
            tone = Tokens.Tone.waiting.current,
            icon = Icons.Rounded.ArrowUpward,
            toneInk = Tokens.ToneInk.waiting.current,
        )
        else -> Pill(factor, modifier.then(spoken), style = PillStyle.NEUTRAL)
    }
}
