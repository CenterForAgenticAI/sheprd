package org.sheprd.remote.ui.chat

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.PhotoLibrary
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.ArrowUpward
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.sheprd.model.TextShortcut
import org.sheprd.remote.ui.theme.SheprdColors

/** What the composer's trailing button does. */
internal enum class ComposerAction { Send, Stop }

/**
 * Stop while the agent answers and nothing is drafted, so the button never
 * hides words or pictures waiting to be sent; Send otherwise.
 */
internal fun composerAction(answering: Boolean, empty: Boolean): ComposerAction =
    if (answering && empty) ComposerAction.Stop else ComposerAction.Send

private val ButtonSize = 40.dp

/**
 * The message capsule, as on iOS: the attach button at its start, the draft,
 * and send or stop at its end, all on one line that grows with the draft. A
 * photo being added or the attached count shows above the line.
 */
@Composable
internal fun ChatComposerCard(
    draft: String,
    onDraftChange: (String) -> Unit,
    placeholder: String,
    imageCount: Int,
    pasting: Boolean,
    action: ComposerAction,
    canSend: Boolean,
    onAttach: () -> Unit,
    onPaste: () -> Unit,
    shortcuts: List<TextShortcut>,
    onUseShortcut: (TextShortcut) -> Unit,
    onClearImages: () -> Unit,
    onSend: () -> Unit,
    onStop: () -> Unit,
    focusRequester: FocusRequester,
    modifier: Modifier = Modifier,
) {
    val colors = MaterialTheme.colorScheme
    val style = MaterialTheme.typography.bodyLarge.copy(color = colors.onSurface)
    Column(
        modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(24.dp))
            .background(colors.surfaceContainerHigh)
            .padding(4.dp),
    ) {
        if (pasting) {
            Text(
                "Adding photo…",
                style = MaterialTheme.typography.labelMedium,
                color = colors.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(start = 12.dp, top = 6.dp, bottom = 2.dp),
            )
        } else if (imageCount > 0) {
            Box(Modifier.padding(start = 8.dp, top = 4.dp, bottom = 2.dp)) { ImagesChip(imageCount, onClearImages) }
        }
        Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(2.dp)) {
            AttachButton(imageCount >= MAX_CHAT_PICTURES, pasting, shortcuts, onAttach, onPaste, onUseShortcut)
            // Weighted, so the fixed-size buttons are measured first and the
            // draft can never take their width.
            BasicTextField(
                value = draft,
                onValueChange = onDraftChange,
                textStyle = style,
                maxLines = 6,
                cursorBrush = SolidColor(colors.primary),
                modifier = Modifier.weight(1f).focusRequester(focusRequester),
                decorationBox = { inner ->
                    Box(
                        Modifier.heightIn(min = ButtonSize).padding(horizontal = 4.dp, vertical = 9.dp),
                        contentAlignment = Alignment.CenterStart,
                    ) {
                        if (draft.isEmpty()) {
                            Text(placeholder, style = style, color = colors.onSurfaceVariant.copy(alpha = 0.7f), maxLines = 1)
                        }
                        inner()
                    }
                },
            )
            when (action) {
                ComposerAction.Stop -> RoundButton(
                    Icons.Default.Stop,
                    "Stop turn",
                    background = SheprdColors.StatusBlocked,
                    tint = Color.White,
                    onClick = onStop,
                )
                ComposerAction.Send -> RoundButton(
                    Icons.Default.ArrowUpward,
                    "Send",
                    // Disabled is an empty ring with a faint arrow, never a second filled
                    // colour, so it can't be mistaken for ready at a glance.
                    background = if (canSend) colors.primary else Color.Transparent,
                    tint = if (canSend) colors.onPrimary else colors.onSurface.copy(alpha = 0.38f),
                    border = if (canSend) null else colors.outline.copy(alpha = 0.5f),
                    enabled = canSend,
                    onClick = onSend,
                )
            }
        }
    }
}

/**
 * The + button: straight to the photo picker, or, once there is a copied photo
 * or a text shortcut to offer, a menu of the photos and then the shortcuts, as on iOS.
 */
@Composable
private fun AttachButton(
    picturesFull: Boolean,
    pasting: Boolean,
    shortcuts: List<TextShortcut>,
    onAttach: () -> Unit,
    onPaste: () -> Unit,
    onUseShortcut: (TextShortcut) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    var canPaste by remember { mutableStateOf(false) }
    val context = LocalContext.current
    val takesPictures = !picturesFull && !pasting
    Box {
        RoundButton(Icons.Default.Add, "Add a photo or shortcut", tint = MaterialTheme.colorScheme.onSurface) {
            // Checked on each tap: the clipboard may change while another app is open.
            canPaste = ClipboardPictures.available(context)
            if (shortcuts.isEmpty() && !canPaste && takesPictures) onAttach() else open = true
        }
        DropdownMenu(
            expanded = open,
            onDismissRequest = { open = false },
            modifier = Modifier.heightIn(max = 420.dp),
        ) {
            if (canPaste) {
                DropdownMenuItem(
                    text = { Text("Paste Photo") },
                    leadingIcon = { Icon(Icons.Outlined.ContentPaste, contentDescription = null) },
                    enabled = takesPictures,
                    onClick = {
                        open = false
                        onPaste()
                    },
                )
            }
            DropdownMenuItem(
                text = { Text("Photo Library") },
                leadingIcon = { Icon(Icons.Outlined.PhotoLibrary, contentDescription = null) },
                enabled = takesPictures,
                onClick = {
                    open = false
                    onAttach()
                },
            )
            if (shortcuts.isEmpty()) return@DropdownMenu
            HorizontalDivider()
            Text(
                "Shortcuts",
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
            )
            shortcuts.forEach { shortcut ->
                DropdownMenuItem(
                    text = { Text(shortcut.label, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    leadingIcon = {
                        Icon(
                            if (shortcut.pinned) Icons.Outlined.PushPin else Icons.Outlined.ChatBubbleOutline,
                            contentDescription = null,
                        )
                    },
                    onClick = {
                        open = false
                        onUseShortcut(shortcut)
                    },
                    modifier = Modifier.widthIn(max = 280.dp),
                )
            }
        }
    }
}

@Composable
private fun ImagesChip(count: Int, onClear: () -> Unit) {
    Row(
        Modifier
            .clip(CircleShape)
            .background(MaterialTheme.colorScheme.primaryContainer)
            .clickable(role = Role.Button, onClickLabel = "Remove photos", onClick = onClear)
            .padding(start = 12.dp, end = 8.dp, top = 6.dp, bottom = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        Text(
            if (count == 1) "1 photo" else "$count photos",
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onPrimaryContainer,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Icon(Icons.Default.Close, contentDescription = null, tint = MaterialTheme.colorScheme.onPrimaryContainer, modifier = Modifier.size(14.dp))
    }
}

@Composable
private fun RoundButton(
    icon: ImageVector,
    description: String,
    background: Color = Color.Transparent,
    tint: Color = MaterialTheme.colorScheme.onSurfaceVariant,
    enabled: Boolean = true,
    size: Dp = ButtonSize,
    border: Color? = null,
    onClick: () -> Unit,
) {
    Box(
        Modifier
            .size(size)
            .clip(CircleShape)
            .background(background)
            .then(if (border != null) Modifier.border(1.5.dp, border, CircleShape) else Modifier)
            .clickable(enabled = enabled, role = Role.Button, onClickLabel = description, onClick = onClick),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = description, tint = tint, modifier = Modifier.size(22.dp))
    }
}
