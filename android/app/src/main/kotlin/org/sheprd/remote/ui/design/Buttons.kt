package org.sheprd.remote.ui.design

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.Mic
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import org.sheprd.remote.ui.theme.SheprdTheme

/**
 * What a button does in its view. Prominent is the one main action (filled),
 * secondary sits beside it (tonal), quiet dismisses or defers (text), and
 * destructive is prominent in the blocked red. Labels are verbs, never "OK".
 */
enum class ButtonRole { PROMINENT, SECONDARY, QUIET, DESTRUCTIVE }

/** A text button in one of the four [ButtonRole]s, with an optional leading glyph. */
@Composable
fun SheprdButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    role: ButtonRole = ButtonRole.PROMINENT,
    icon: ImageVector? = null,
    enabled: Boolean = true,
    tint: Color? = null,
) {
    val content: @Composable () -> Unit = {
        Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s), verticalAlignment = Alignment.CenterVertically) {
            if (icon != null) Icon(icon, contentDescription = null, modifier = Modifier.size(Tokens.Icon.sm + 2.dp))
            Text(text, maxLines = 1)
        }
    }
    val tall = modifier.sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
    when (role) {
        ButtonRole.PROMINENT -> Button(
            onClick = onClick,
            modifier = tall,
            enabled = enabled,
            colors = if (tint != null) ButtonDefaults.buttonColors(containerColor = tint, contentColor = Color.White) else ButtonDefaults.buttonColors(),
        ) { content() }
        ButtonRole.DESTRUCTIVE -> Button(
            onClick = onClick,
            modifier = tall,
            enabled = enabled,
            colors = ButtonDefaults.buttonColors(containerColor = Tokens.Status.blocked.current, contentColor = Color.White),
        ) { content() }
        ButtonRole.SECONDARY -> FilledTonalButton(
            onClick = onClick,
            modifier = tall,
            enabled = enabled,
            colors = if (tint != null) {
                ButtonDefaults.filledTonalButtonColors(containerColor = tint.copy(alpha = 0.22f), contentColor = MaterialTheme.colorScheme.onSurface)
            } else {
                ButtonDefaults.filledTonalButtonColors()
            },
        ) { content() }
        ButtonRole.QUIET -> TextButton(onClick = onClick, modifier = tall, enabled = enabled) { content() }
    }
}

/**
 * A round icon button: `Tokens.Size.iconCircle` across with a
 * `Tokens.Icon.md` glyph, inside a touch target of at least
 * `Tokens.Size.tapTargetAndroid`. Prominent fills it with the primary color.
 */
@Composable
fun IconCircleButton(
    icon: ImageVector,
    contentDescription: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    role: ButtonRole = ButtonRole.QUIET,
    enabled: Boolean = true,
) {
    val (fill, ink) = when (role) {
        ButtonRole.PROMINENT -> MaterialTheme.colorScheme.primary to MaterialTheme.colorScheme.onPrimary
        ButtonRole.DESTRUCTIVE -> Tokens.Status.blocked.current to Color.White
        ButtonRole.SECONDARY -> MaterialTheme.colorScheme.secondaryContainer to MaterialTheme.colorScheme.onSecondaryContainer
        ButtonRole.QUIET -> Color.Transparent to MaterialTheme.colorScheme.onSurfaceVariant
    }
    // The outer box reserves the tap target's room; the clickable circle
    // carries the name, so TalkBack reads one named button. A clickable
    // Material Surface already widens its touch area to the minimum.
    Box(modifier = modifier.size(Tokens.Size.tapTargetAndroid), contentAlignment = Alignment.Center) {
        Surface(
            onClick = onClick,
            enabled = enabled,
            shape = CircleShape,
            color = fill,
            contentColor = ink,
            modifier = Modifier
                .size(Tokens.Size.iconCircle)
                .semantics { this.contentDescription = contentDescription },
        ) {
            Box(contentAlignment = Alignment.Center) {
                Icon(icon, contentDescription = null, modifier = Modifier.size(Tokens.Icon.md))
            }
        }
    }
}

@Preview(name = "Buttons")
@Composable
private fun ButtonsPreview() {
    SheprdTheme {
        Row(Modifier.padding(Tokens.Space.xl), horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m), verticalAlignment = Alignment.CenterVertically) {
            SheprdButton("Pair", onClick = {})
            SheprdButton("Explore the demo", onClick = {}, role = ButtonRole.SECONDARY)
            SheprdButton("Not now", onClick = {}, role = ButtonRole.QUIET)
            SheprdButton("Allow once", onClick = {}, role = ButtonRole.DESTRUCTIVE)
            IconCircleButton(Icons.Rounded.ArrowUpward, "Send", onClick = {}, role = ButtonRole.PROMINENT)
            IconCircleButton(Icons.Rounded.Add, "Attach", onClick = {})
            IconCircleButton(Icons.Rounded.Mic, "Dictate", onClick = {})
            IconCircleButton(Icons.Rounded.Stop, "Stop", onClick = {}, role = ButtonRole.DESTRUCTIVE)
        }
    }
}
