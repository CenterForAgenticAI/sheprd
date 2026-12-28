package org.sheprd.remote.ui.chat.component

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.serialization.json.JsonElement
import org.sheprd.luau.Look
import org.sheprd.luau.Node
import org.sheprd.luau.Tappable
import org.sheprd.luau.TextScale
import org.sheprd.luau.Tone
import org.sheprd.remote.ui.design.ThemedColor
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.theme.LocalCodeFontFamily

/** The look of the card around an element, which everything in it follows. */
internal val LocalLook = compositionLocalOf { Look.QUIET }

/** What a component's controls do, for the component being drawn. */
internal class ComponentActions(
    val slot: ComponentSlot,
    val send: (JsonElement) -> Unit,
    val open: (String) -> Unit,
    val run: (String) -> Unit,
) {
    /** What a tap on [on] does, or null when it does nothing. */
    fun tap(on: Tappable): (() -> Unit)? {
        val msg = on.msg
        val url = on.url
        val shell = (on as? Node.Button)?.shell
        return when {
            on.disabled -> null
            msg != null -> ({ send(msg) })
            url != null -> ({ open(url) })
            shell != null -> ({ run(shell) })
            else -> null
        }
    }
}

internal val LocalComponentActions = staticCompositionLocalOf<ComponentActions> { error("No component is being drawn") }

/** Lines between parts, quiet in both appearances. */
internal val lineColor: Color
    @Composable @ReadOnlyComposable
    get() = wash(0.16f)

/** The surface with [share] of the text color over it: empty tracks, code, and button fills. */
@Composable
@ReadOnlyComposable
internal fun wash(share: Float): Color =
    MaterialTheme.colorScheme.onSurface.copy(alpha = share).compositeOver(MaterialTheme.colorScheme.surface)

/** A tone for text and glyphs, at least 4.5:1. */
internal val Tone.ink: Color
    @Composable @ReadOnlyComposable
    get() = when (this) {
        Tone.NORMAL -> MaterialTheme.colorScheme.onSurface
        Tone.MUTED -> MaterialTheme.colorScheme.onSurfaceVariant
        Tone.ACCENT -> MaterialTheme.colorScheme.primary
        Tone.SUCCESS -> Tokens.ToneInk.ready.current
        Tone.WARNING -> Tokens.ToneInk.waiting.current
        Tone.DANGER, Tone.ATTENTION -> Tokens.ToneInk.attention.current
    }

/** The same tone for bars, lines, and tints, at least 3:1. */
internal val Tone.fill: Color
    @Composable @ReadOnlyComposable
    get() = signal?.current ?: ink

/** The same tone under text: its color, then the text's. */
internal val Tone.solid: Pair<Color, Color>
    @Composable @ReadOnlyComposable
    get() = when (this) {
        Tone.NORMAL, Tone.ACCENT -> MaterialTheme.colorScheme.primary to MaterialTheme.colorScheme.onPrimary
        Tone.MUTED -> Tokens.ToneSolid.other to Color.White
        Tone.SUCCESS -> Tokens.ToneSolid.ready to Color.White
        Tone.WARNING -> Tokens.ToneSolid.waiting to Color.White
        Tone.DANGER, Tone.ATTENTION -> Tokens.ToneSolid.attention to Color.White
    }

private val Tone.signal: ThemedColor?
    get() = when (this) {
        Tone.SUCCESS -> Tokens.Tone.ready
        Tone.WARNING -> Tokens.Tone.waiting
        Tone.DANGER, Tone.ATTENTION -> Tokens.Tone.attention
        Tone.NORMAL, Tone.MUTED, Tone.ACCENT -> null
    }

/** A text size's type role, in the code font where the look is an instrument's. */
internal val TextScale.style: TextStyle
    @Composable @ReadOnlyComposable
    get() = when (this) {
        TextScale.SMALL -> MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.Normal)
        TextScale.NORMAL -> MaterialTheme.typography.bodyMedium
        TextScale.LARGE -> MaterialTheme.typography.titleLarge.copy(fontWeight = FontWeight.Normal)
    }.looked

/** This role as the look writes it: an instrument is dense and monospaced. */
internal val TextStyle.looked: TextStyle
    @Composable @ReadOnlyComposable
    get() = if (LocalLook.current != Look.INSTRUMENT) {
        this
    } else {
        copy(fontFamily = LocalCodeFontFamily.current, fontSize = fontSize * DENSE, lineHeight = lineHeight * DENSE)
    }

private const val DENSE = 0.9f

/** A control's or a tile's corners: none in an instrument. */
@Composable
@ReadOnlyComposable
internal fun lookShape(radius: Dp): Shape =
    if (LocalLook.current == Look.INSTRUMENT) RectangleShape else RoundedCornerShape(radius)

/** Between a frame and what it holds. */
internal val Look.inset: Dp
    get() = when (this) {
        Look.QUIET -> 0.dp
        Look.CARD, Look.TILES -> Tokens.Space.l
        Look.INSTRUMENT -> Tokens.Space.m
    }
