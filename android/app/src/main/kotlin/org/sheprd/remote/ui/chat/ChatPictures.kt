package org.sheprd.remote.ui.chat

import androidx.compose.runtime.Immutable
import org.sheprd.model.Author
import org.sheprd.model.ChatImage
import org.sheprd.model.Entry
import org.sheprd.model.EntryKind
import java.util.Base64

/**
 * One picture of a chat: one the agent linked from its message or a tool
 * returned, or one the person attached to a prompt. Matches iOS
 * `TranscriptPicture`.
 */
@Immutable
internal data class ChatPicture(
    val entryId: Long,
    val author: Author,
    val image: ChatImage,
    /** What the picture shows, as the agent put it: a title line, then any detail. */
    val caption: String?,
) {
    /** The caption's first line, shown under the picture and as the viewer's title. */
    val title: String? get() = caption?.lineSequence()?.firstOrNull()?.trim()?.takeIf { it.isNotEmpty() }

    /** The caption after its first line, if any. */
    val detail: String? get() = caption?.substringAfter('\n', "")?.trim()?.takeIf { it.isNotEmpty() }

    companion object {
        /** The picture an entry holds, or null for any other entry. */
        fun from(entry: Entry): ChatPicture? {
            val kind = entry.kind as? EntryKind.Image ?: return null
            return ChatPicture(entry.id, kind.author, kind.image, kind.caption?.trim()?.takeIf { it.isNotEmpty() })
        }
    }
}

/** The pure parts of showing a picture: which ones decode, and how small to decode them. */
internal object PictureDecoding {
    /** Longest side, in pixels, of a picture in the chat list: a phone's width at 3x. */
    const val ROW_MAX_SIDE = 1080

    /** Longest side, in pixels, of a picture in the full-screen viewer, kept sharp when zoomed. */
    const val VIEWER_MAX_SIDE = 2560

    /**
     * Whether Android's bitmap decoder can read this MIME type. Vector
     * pictures such as SVG are not bitmaps, and anything not `image/` is
     * not a picture at all.
     */
    fun isDecodable(mimeType: String): Boolean {
        val type = mimeType.substringBefore(';').trim().lowercase()
        if (!type.startsWith("image/")) return false
        return type !in setOf("image/svg+xml", "image/svg")
    }

    /** The picture's bytes, or null when its type cannot be shown or its base64 is malformed. */
    fun bytes(image: ChatImage): ByteArray? {
        if (!isDecodable(image.mimeType)) return null
        return try {
            // Strict, but without the line breaks some encoders insert.
            val data = if (image.data.any { it.isWhitespace() }) image.data.filterNot { it.isWhitespace() } else image.data
            Base64.getDecoder().decode(data).takeIf { it.isNotEmpty() }
        } catch (_: IllegalArgumentException) {
            null
        }
    }

    /**
     * The power-of-two `inSampleSize` that shrinks a `width`×`height`
     * picture as far as possible while its longest side stays at least
     * `maxSide`, so memory stays bounded without losing needed detail.
     */
    fun sampleSize(width: Int, height: Int, maxSide: Int): Int {
        val longest = maxOf(width, height)
        if (longest <= 0 || maxSide <= 0) return 1
        var sample = 1
        while (longest / (sample * 2) >= maxSide) sample *= 2
        return sample
    }

    /** The size to scale a decoded `width`×`height` picture to so its longest side is at most `maxSide`. */
    fun fittedSize(width: Int, height: Int, maxSide: Int): Pair<Int, Int> {
        val longest = maxOf(width, height)
        if (longest <= maxSide || longest <= 0) return width to height
        val scale = maxSide.toDouble() / longest
        return maxOf(1, (width * scale).toInt()) to maxOf(1, (height * scale).toInt())
    }

    /**
     * The index of the `)` closing a Markdown picture, `![caption](target)`,
     * that starts at [start], or -1 when none starts there.
     */
    fun imageLinkEnd(text: String, start: Int): Int {
        if (!text.startsWith("![", start)) return -1
        val mid = text.indexOf("](", start + 2)
        if (mid < 0) return -1
        val end = text.indexOf(')', mid + 2)
        return if (end > mid + 2 && text.substring(mid + 2, end).isNotBlank()) end else -1
    }
}
