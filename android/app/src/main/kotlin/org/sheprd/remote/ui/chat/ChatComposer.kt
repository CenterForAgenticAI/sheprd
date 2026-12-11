package org.sheprd.remote.ui.chat

import android.graphics.Bitmap
import android.net.Uri
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.ChatBubbleOutline
import androidx.compose.material.icons.outlined.ContentPaste
import androidx.compose.material.icons.outlined.Image
import androidx.compose.material.icons.outlined.PhotoLibrary
import androidx.compose.material.icons.outlined.PushPin
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.CircularProgressIndicator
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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.model.TextShortcut
import org.sheprd.remote.ui.design.ComposerAction
import org.sheprd.remote.ui.design.ComposerBar
import org.sheprd.remote.ui.design.ComposerButton
import org.sheprd.remote.ui.design.Tokens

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

private val ThumbnailSize = 56.dp

/** The pictures waiting to be sent, each with its own way out; a spinner stands for one still being pasted. */
@Composable
private fun PictureStrip(images: List<Uri>, pasting: Boolean, onRemove: (Uri) -> Unit) {
    Row(Modifier.horizontalScroll(rememberScrollState()), horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
        images.forEachIndexed { index, uri ->
            key(uri) { PictureThumbnail(uri, "Photo ${index + 1}", onRemove = { onRemove(uri) }) }
        }
        if (pasting) {
            ThumbnailTile(Modifier.semantics { contentDescription = "Adding photo" }) {
                CircularProgressIndicator(Modifier.size(Tokens.Icon.md), strokeWidth = 2.dp)
            }
        }
    }
}

/** One waiting picture. All of it removes the picture, as the ✕ alone is too small to touch. */
@Composable
private fun PictureThumbnail(uri: Uri, name: String, onRemove: () -> Unit) {
    val context = LocalContext.current
    val side = with(LocalDensity.current) { ThumbnailSize.roundToPx() } * 2
    val bitmap by produceState<Bitmap?>(null, uri) {
        value = withContext(Dispatchers.IO) { decodePicture(context, uri, side) }
    }
    ThumbnailTile(
        Modifier
            .clickable(role = Role.Button, onClickLabel = "Remove", onClick = onRemove)
            .semantics { contentDescription = name },
    ) {
        val shown = bitmap
        if (shown == null) {
            Icon(Icons.Outlined.Image, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.size(Tokens.Icon.md))
        } else {
            Image(shown.asImageBitmap(), contentDescription = null, contentScale = ContentScale.Crop, modifier = Modifier.fillMaxSize())
        }
        Box(
            Modifier
                .align(Alignment.TopEnd)
                .padding(Tokens.Space.xs)
                .size(18.dp)
                .background(Color.Black.copy(alpha = 0.6f), CircleShape),
            contentAlignment = Alignment.Center,
        ) {
            Icon(Icons.Rounded.Close, contentDescription = null, tint = Color.White, modifier = Modifier.size(Tokens.Icon.xs))
        }
    }
}

@Composable
private fun ThumbnailTile(modifier: Modifier, content: @Composable BoxScope.() -> Unit) {
    Box(
        Modifier
            .size(ThumbnailSize)
            .clip(RoundedCornerShape(Tokens.Radius.md))
            .background(MaterialTheme.colorScheme.surfaceContainerHigh)
            .then(modifier),
        contentAlignment = Alignment.Center,
        content = content,
    )
}
