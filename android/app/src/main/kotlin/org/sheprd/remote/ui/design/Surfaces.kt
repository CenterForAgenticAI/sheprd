package org.sheprd.remote.ui.design

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ChatBubbleOutline
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Hub
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import org.sheprd.remote.ui.theme.SheprdTheme

/**
 * A colored icon tile: the tint at 16% behind its glyph, as Settings rows and
 * banners lead with. The glyph is `size` × `Tokens.Ratio.tileGlyph`, so it
 * never drops below `Tokens.Icon.md` at the default size.
 */
@Composable
fun SettingsIconTile(
    icon: ImageVector,
    tint: Color,
    modifier: Modifier = Modifier,
    size: androidx.compose.ui.unit.Dp = Tokens.Size.settingsTileAndroid,
) {
    Box(
        modifier = modifier
            .size(size)
            .clip(RoundedCornerShape(Tokens.Radius.sm))
            .background(tint.copy(alpha = 0.16f)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(imageVector = icon, contentDescription = null, tint = tint, modifier = Modifier.size(size * Tokens.Ratio.tileGlyph))
    }
}

/**
 * An offer, notice or tip: the tone at 12% with a 30% border (radius lg), a
 * 40 icon tile, a title, a body (left out when blank), up to two actions, and
 * an optional dismiss. [iconLabel] speaks what the glyph means, such as a
 * level, so it is never carried by the tone alone.
 */
@Composable
fun BannerCard(
    icon: ImageVector,
    tone: Color,
    title: String,
    body: String,
    modifier: Modifier = Modifier,
    actionLabel: String? = null,
    onAction: (() -> Unit)? = null,
    secondaryActionLabel: String? = null,
    onSecondaryAction: (() -> Unit)? = null,
    onDismiss: (() -> Unit)? = null,
    dismissLabel: String = "Dismiss",
    iconLabel: String? = null,
) {
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(Tokens.Radius.lg),
        color = tone.copy(alpha = Tokens.Opacity.bannerFill),
        border = BorderStroke(1.dp, tone.copy(alpha = Tokens.Opacity.bannerBorder)),
    ) {
        Column(modifier = Modifier.padding(Tokens.Space.xl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
            Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                SettingsIconTile(
                    icon = icon,
                    tint = tone,
                    modifier = if (iconLabel != null) Modifier.semantics { contentDescription = iconLabel } else Modifier,
                )
                Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
                    Text(title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, color = MaterialTheme.colorScheme.onSurface)
                    if (body.isNotBlank()) {
                        Text(body, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                if (onDismiss != null) {
                    IconCircleButton(Icons.Rounded.Close, dismissLabel, onClick = onDismiss, modifier = Modifier.padding(0.dp))
                }
            }
            if (actionLabel != null && onAction != null) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m, Alignment.End),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (secondaryActionLabel != null && onSecondaryAction != null) {
                        SheprdButton(secondaryActionLabel, onClick = onSecondaryAction, role = ButtonRole.QUIET)
                    }
                    SheprdButton(actionLabel, onClick = onAction, tint = tone)
                }
            }
        }
    }
}

/**
 * What a list or screen shows with nothing in it: a symbol, a title, one
 * sentence, and at most two actions, centered without a card.
 */
@Composable
fun EmptyState(
    icon: ImageVector,
    title: String,
    message: String,
    modifier: Modifier = Modifier,
    actionLabel: String? = null,
    onAction: (() -> Unit)? = null,
    secondaryActionLabel: String? = null,
    onSecondaryAction: (() -> Unit)? = null,
) {
    Column(
        modifier = modifier.fillMaxWidth().padding(horizontal = Tokens.Space.xxxl, vertical = Tokens.Space.xxxl),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        Icon(icon, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(Tokens.Icon.xl + Tokens.Icon.lg))
        Text(title, style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.onSurface, textAlign = TextAlign.Center)
        Text(
            message,
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            modifier = Modifier.widthIn(max = 320.dp),
        )
        if (actionLabel != null && onAction != null) {
            SheprdButton(actionLabel, onClick = onAction, modifier = Modifier.padding(top = Tokens.Space.s))
        }
        if (secondaryActionLabel != null && onSecondaryAction != null) {
            SheprdButton(secondaryActionLabel, onClick = onSecondaryAction, role = ButtonRole.QUIET)
        }
    }
}

@Preview(name = "Banner and empty state")
@Composable
private fun SurfacesPreview() {
    SheprdTheme {
        Column(Modifier.padding(Tokens.Space.xl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xl)) {
            BannerCard(
                icon = Icons.Rounded.Hub,
                tone = Color(0xFF7B74F7),
                title = "Join the studio fleet",
                body = "studio offers 2 more computers to this phone.",
                actionLabel = "Join",
                onAction = {},
                secondaryActionLabel = "Later",
                onSecondaryAction = {},
                onDismiss = {},
            )
            EmptyState(
                icon = Icons.Rounded.ChatBubbleOutline,
                title = "No chats yet",
                message = "Start an agent on a paired computer and it shows up here.",
                actionLabel = "New chat",
                onAction = {},
            )
        }
    }
}
