package org.sheprd.remote.ui.design

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.Person
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.BiasAlignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.dp
import org.sheprd.model.DemoLibrary
import org.sheprd.model.LibraryAuthor
import org.sheprd.model.LibraryItem
import org.sheprd.model.LibraryKind
import org.sheprd.model.LibraryText
import org.sheprd.remote.ui.theme.SheprdTheme

/** The glyph that stands for a kind of Library item. */
val LibraryKind.icon: ImageVector
    get() = when (this) {
        LibraryKind.MEDIA -> Icons.Rounded.Image
        LibraryKind.MOCKUP -> Icons.Rounded.Code
        LibraryKind.FILE -> Icons.Rounded.Description
        LibraryKind.LINK -> Icons.Rounded.Link
    }

/** One way into the Library: a kind's glyph, its name, and how many there are. */
@Composable
fun LibraryTile(kind: LibraryKind, count: String?, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(Tokens.Radius.md),
        color = MaterialTheme.colorScheme.surfaceContainer,
        modifier = modifier.sizeIn(minHeight = 64.dp),
    ) {
        Row(
            Modifier.padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.l),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
        ) {
            Icon(kind.icon, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(Tokens.Icon.lg))
            Column {
                Text(kind.label, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (count != null) {
                    Text(
                        count,
                        style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

/**
 * An item's preview cropped to the space, its top kept, or a tile with the
 * file's type or the kind's glyph. A live page or a video says so on it.
 */
@Composable
fun LibraryPreview(item: LibraryItem, preview: ImageBitmap?, shape: Shape, modifier: Modifier = Modifier, badged: Boolean = false) {
    Box(
        modifier.clip(shape).background(MaterialTheme.colorScheme.surfaceContainerHigh),
        contentAlignment = Alignment.Center,
    ) {
        val type = item.extension.takeIf { item.kind == LibraryKind.FILE }
        when {
            preview != null -> Image(
                preview,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                // A tall screenshot is told by its upper part.
                alignment = BiasAlignment(0f, -0.56f),
                modifier = Modifier.fillMaxSize(),
            )
            type != null -> Text(type, style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.Bold, maxLines = 1)
            else -> Icon(item.kind.icon, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(Tokens.Icon.lg))
        }
        val badge = when {
            !badged -> null
            item.kind == LibraryKind.MOCKUP -> "Live page"
            item.isVideo -> "Video"
            else -> null
        }
        if (badge != null) {
            Surface(
                color = Color.Black.copy(alpha = 0.72f),
                contentColor = Color.White,
                shape = RoundedCornerShape(Tokens.Radius.xs),
                modifier = Modifier.align(Alignment.BottomEnd).padding(Tokens.Space.s),
            ) {
                Row(Modifier.padding(horizontal = Tokens.Space.s, vertical = Tokens.Space.xxs), verticalAlignment = Alignment.CenterVertically) {
                    if (item.isVideo) Icon(Icons.Rounded.PlayArrow, contentDescription = null, modifier = Modifier.size(Tokens.Icon.sm))
                    Text(badge, style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}

/** Who sent an item, the agent's tile or a person, and [text] saying where. */
@Composable
fun LibrarySource(
    item: LibraryItem,
    text: String,
    modifier: Modifier = Modifier,
    color: Color = MaterialTheme.colorScheme.onSurfaceVariant,
    maxLines: Int = 1,
) {
    Row(modifier, verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
        if (item.author == LibraryAuthor.USER) {
            Icon(Icons.Rounded.Person, contentDescription = "You", tint = color, modifier = Modifier.size(Tokens.Size.agentIconSmall))
        } else {
            AgentIcon(item.agent, size = AgentIconSize.SMALL)
        }
        Text(text, style = MaterialTheme.typography.labelSmall, color = color, maxLines = maxLines, overflow = TextOverflow.Ellipsis)
    }
}

/**
 * A picture or page with its caption: in a grid over where and when it was
 * sent, or in a [strip] over one line of each.
 */
@Composable
fun LibraryCard(item: LibraryItem, preview: ImageBitmap?, time: String, onClick: () -> Unit, modifier: Modifier = Modifier, strip: Boolean = false) {
    Column(
        modifier
            .then(if (strip) Modifier.width(152.dp) else Modifier)
            .clip(RoundedCornerShape(Tokens.Radius.sm))
            .clickable(onClick = onClick)
            .spoken(item, time, onClick)
            // Clear of the press shape's corners.
            .padding(bottom = Tokens.Space.s),
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs),
    ) {
        LibraryPreview(item, preview, RoundedCornerShape(Tokens.Radius.sm), Modifier.fillMaxWidth().height(if (strip) 112.dp else 136.dp), badged = true)
        Text(
            item.label,
            style = if (strip) MaterialTheme.typography.bodySmall else MaterialTheme.typography.bodyMedium,
            fontWeight = FontWeight.Medium,
            maxLines = if (strip) 1 else 2,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(horizontal = if (strip) Tokens.Space.xs else Tokens.Space.xxs),
        )
        if (strip) {
            Text(
                item.host.label,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(horizontal = Tokens.Space.xs),
            )
        } else {
            val place = if (item.purged) "File purged" else item.host.label
            LibrarySource(item, listOf(place, time).filter { it.isNotEmpty() }.joinToString(" · "), Modifier.padding(horizontal = Tokens.Space.xxs))
        }
    }
}

/** A Library item in a list: its preview, title, address or details, the chat it came from, and when. */
@Composable
internal fun LibraryRow(
    item: LibraryItem,
    preview: ImageBitmap?,
    time: String,
    position: SettingsItemPosition,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    SettingsCardItem(position = position, onClick = onClick, modifier = modifier.spoken(item, time, onClick)) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.l),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
        ) {
            LibraryPreview(item, preview, RoundedCornerShape(Tokens.Radius.sm), Modifier.size(Tokens.Size.agentIconLarge))
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
                Text(item.label, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.SemiBold, maxLines = 2, overflow = TextOverflow.Ellipsis)
                LibraryText.summary(item)?.takeIf { it != item.label }?.let { summary ->
                    Text(
                        summary,
                        style = MaterialTheme.typography.bodySmall,
                        color = if (item.kind == LibraryKind.LINK) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                LibrarySource(item, LibraryText.source(item))
            }
            Text(
                time,
                style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** Read as one sentence, so its parts are not heard one by one. */
private fun Modifier.spoken(item: LibraryItem, time: String, onOpen: () -> Unit): Modifier = clearAndSetSemantics {
    contentDescription = LibraryText.spoken(item, time)
    role = Role.Button
    onClick(label = "Open") { onOpen(); true }
}

@Preview(name = "Library parts")
@Composable
private fun LibraryPartsPreview() {
    val items = DemoLibrary.items(0)
    SheprdTheme {
        Surface {
            Column(Modifier.padding(Tokens.Space.xl), verticalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                    LibraryTile(LibraryKind.MEDIA, "612", onClick = {}, Modifier.weight(1f))
                    LibraryTile(LibraryKind.LINK, null, onClick = {}, Modifier.weight(1f))
                }
                items.take(3).forEachIndexed { index, item -> LibraryRow(item, null, "22:04", settingsPositionFor(index, 3), onClick = {}) }
                LibraryCard(items.first { it.kind == LibraryKind.MOCKUP }, null, "21:31", onClick = {}, Modifier.width(160.dp))
            }
        }
    }
}
