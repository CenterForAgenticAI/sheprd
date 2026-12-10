package org.sheprd.remote.ui.library

import android.graphics.Bitmap
import android.text.format.DateFormat
import android.util.LruCache
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import java.util.Date
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.model.LibraryEntry
import org.sheprd.model.LibraryMerge
import org.sheprd.remote.data.LibraryFiles
import org.sheprd.remote.ui.chat.decodePicture

/** Decoded previews, bounded by bytes, so scrolling back shows one in the same frame. An id names one preview for good. */
private val previews = object : LruCache<String, Bitmap>(24 * 1024 * 1024) {
    override fun sizeOf(key: String, value: Bitmap): Int = value.allocationByteCount
}

/** The item's preview, null until it is read or when none is to be had. */
@Composable
internal fun rememberLibraryPreview(entry: LibraryEntry, files: LibraryFiles): ImageBitmap? {
    if (!entry.item.hasThumb) return null
    var bitmap by remember(entry.id) { mutableStateOf(previews.get(entry.id)) }
    LaunchedEffect(entry.id, entry.devices) {
        if (bitmap != null) return@LaunchedEffect
        val bytes = files.preview(entry) ?: return@LaunchedEffect
        bitmap = withContext(Dispatchers.Default) { decodePicture(bytes, LibraryFiles.PREVIEW_SIDE) }?.also { previews.put(entry.id, it) }
    }
    return remember(bitmap) { bitmap?.asImageBitmap() }
}

/** The time of day an item was sent, in the phone's 12 or 24 hour format. */
@Composable
internal fun rememberSentTime(): (Long) -> String {
    val context = LocalContext.current
    return remember(context) {
        val format = DateFormat.getTimeFormat(context)
        val read: (Long) -> String = { at -> format.format(Date(at)) }
        read
    }
}

/** When an item was sent, for lists no day's title divides: the time today, the day before that. */
@Composable
internal fun rememberSentWhen(): (Long) -> String {
    val time = rememberSentTime()
    return remember(time) {
        val read: (Long) -> String = { at -> LibraryMerge.shortDay(at, System.currentTimeMillis()) ?: time(at) }
        read
    }
}
