package org.sheprd.remote.ui.chat

import android.net.Uri
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.PhotoLibrary
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.model.TextShortcut
import org.sheprd.remote.ui.design.ComposerAction
import org.sheprd.remote.ui.design.ComposerBar
import org.sheprd.remote.ui.design.ComposerButton
import org.sheprd.remote.ui.design.ComposerPicture
import org.sheprd.remote.ui.design.ComposerPicturePending
import org.sheprd.remote.ui.design.ComposerPictureSize
import org.sheprd.remote.ui.design.ComposerPictures

/**
 * What the composer's one trailing button does. While the agent answers it is
 * Stop only with nothing drafted, so it never hides words or pictures waiting
 * to be sent.
 */
internal fun composerAction(
    answering: Boolean,
    empty: Boolean,
    dictation: Dictation.Phase = Dictation.Phase.IDLE,
): ComposerAction = when {
    dictation == Dictation.Phase.LISTENING -> ComposerAction.STOP_DICTATING
    dictation == Dictation.Phase.FINISHING -> ComposerAction.FINISH_DICTATING
    !empty -> ComposerAction.SEND
    answering -> ComposerAction.STOP
    else -> ComposerAction.DICTATE
}

/** The chat's [ComposerBar]: its + menu, the pictures waiting to be sent, and what its button does. */
@Composable
internal fun ChatComposer(
    draft: String,
    onDraftChange: (String) -> Unit,
    placeholder: String,
    images: List<Uri>,
    pasting: Boolean,
    action: ComposerAction,
    canSend: Boolean,
    onAttach: () -> Unit,
    onPaste: () -> Unit,
    shortcuts: List<TextShortcut>,
    onUseShortcut: (TextShortcut) -> Unit,
    onRemoveImage: (Uri) -> Unit,
    onAction: () -> Unit,
    focusRequester: FocusRequester,
    modifier: Modifier = Modifier,
) {
    ComposerBar(
        value = draft,
        onValueChange = onDraftChange,
        placeholder = placeholder,
        action = action,
        onAction = onAction,
        modifier = modifier,
        actionEnabled = action != ComposerAction.SEND || canSend,
        focusRequester = focusRequester,
        pictures = if (images.isEmpty() && !pasting) null else ({ PictureStrip(images, pasting, onRemoveImage) }),
    ) {
        AttachButton(images.size >= MAX_CHAT_PICTURES, pasting, shortcuts, onAttach, onPaste, onUseShortcut)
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
        ComposerButton(Icons.Rounded.Add, "Add a photo or shortcut", onClick = {
            // Checked on each tap: the clipboard may change while another app is open.
            canPaste = ClipboardPictures.available(context)
            if (shortcuts.isEmpty() && !canPaste && takesPictures) onAttach() else open = true
        })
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

/** The pictures waiting to be sent, each with its own way out, and a spinner for one still being pasted. */
@Composable
private fun PictureStrip(images: List<Uri>, pasting: Boolean, onRemove: (Uri) -> Unit) {
    ComposerPictures {
        images.forEachIndexed { index, uri ->
            key(uri) { ComposerPicture(rememberThumbnail(uri), "Photo ${index + 1}", onRemove = { onRemove(uri) }) }
        }
        if (pasting) ComposerPicturePending()
    }
}

/** The picture at [uri] at thumbnail size, or null while it loads or when it cannot be read. */
@Composable
private fun rememberThumbnail(uri: Uri): ImageBitmap? {
    val context = LocalContext.current
    val side = with(LocalDensity.current) { ComposerPictureSize.roundToPx() } * 2
    val thumbnail by produceState<ImageBitmap?>(null, uri, side) {
        value = withContext(Dispatchers.IO) { decodePicture(context, uri, side)?.asImageBitmap() }
    }
    return thumbnail
}
