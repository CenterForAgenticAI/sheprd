package org.sheprd.remote.ui.chat

import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.rounded.ChatBubbleOutline
import androidx.compose.material.icons.rounded.ContentPaste
import androidx.compose.material.icons.rounded.PhotoLibrary
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.TextShortcut

/** The composer's + menu: a copied photo and the photo library, then the text shortcuts, as on iOS. */
@Composable
internal fun AttachMenu(
    expanded: Boolean,
    canPaste: Boolean,
    picturesEnabled: Boolean,
    shortcuts: List<TextShortcut>,
    shortcutsEnabled: Boolean,
    onDismiss: () -> Unit,
    onPaste: () -> Unit,
    onPhotos: () -> Unit,
    onShortcut: (TextShortcut) -> Unit,
) {
    DropdownMenu(expanded = expanded, onDismissRequest = onDismiss) {
        AttachMenuItems(
            canPaste = canPaste,
            picturesEnabled = picturesEnabled,
            shortcuts = shortcuts,
            shortcutsEnabled = shortcutsEnabled,
            onPaste = { onDismiss(); onPaste() },
            onPhotos = { onDismiss(); onPhotos() },
            onShortcut = { onDismiss(); onShortcut(it) },
        )
    }
}

@Composable
internal fun AttachMenuItems(
    canPaste: Boolean,
    picturesEnabled: Boolean,
    shortcuts: List<TextShortcut>,
    shortcutsEnabled: Boolean,
    onPaste: () -> Unit,
    onPhotos: () -> Unit,
    onShortcut: (TextShortcut) -> Unit,
) {
    if (canPaste) {
        DropdownMenuItem(
            text = { Text("Paste Photo") },
            leadingIcon = { Icon(Icons.Rounded.ContentPaste, contentDescription = null) },
            enabled = picturesEnabled,
            onClick = onPaste,
        )
    }
    DropdownMenuItem(
        text = { Text("Photo Library") },
        leadingIcon = { Icon(Icons.Rounded.PhotoLibrary, contentDescription = null) },
        enabled = picturesEnabled,
        onClick = onPhotos,
    )
    if (shortcuts.isEmpty()) return
    HorizontalDivider(Modifier.padding(vertical = 4.dp))
    Text(
        "Shortcuts",
        style = MaterialTheme.typography.labelMedium,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp).semantics { heading() },
    )
    for (shortcut in shortcuts) {
        DropdownMenuItem(
            text = { Text(shortcut.label, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            leadingIcon = {
                Icon(
                    if (shortcut.pinned) Icons.Outlined.PushPin else Icons.Rounded.ChatBubbleOutline,
                    contentDescription = if (shortcut.pinned) "Pinned" else null,
                )
            },
            enabled = shortcutsEnabled,
            onClick = { onShortcut(shortcut) },
        )
    }
}
