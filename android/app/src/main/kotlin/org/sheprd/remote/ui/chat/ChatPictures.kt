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
        // The bytes are untrusted: past the protocol's bound, show the failure row.
        if (image.data.length > ChatImage.MAX_DATA) return null
        return try {
            // Strict, but without the line breaks some encoders insert.
            val data = if (image.data.any { it.isWhitespace() }) image.data.filterNot { it.isWhitespace() } else image.data
            Base64.getDecoder().decode(data).takeIf { it.isNotEmpty() }
        } catch (_: IllegalArgumentException) {
            null
        } catch (_: OutOfMemoryError) {
            null
        }
    }

    /**
     * The size to decode a `width`×`height` picture at so its longest side
     * is at most `maxSide`: the decoder allocates only this, however large
     * the picture says it is.
     */
    fun fittedSize(width: Int, height: Int, maxSide: Int): Pair<Int, Int> {
        val longest = maxOf(width, height)
        if (longest <= maxSide || longest <= 0) return width to height
        val scale = maxSide.toDouble() / longest
        return maxOf(1, (width * scale).toInt()) to maxOf(1, (height * scale).toInt())
    }
}

/** A Markdown picture, `![caption](target "title")`, found in a message's text. */
internal data class PictureLink(
    /** The index of the `)` that closes it. */
    val end: Int,
    val caption: String,
    val target: String,
) {
    /**
     * Whether the target is a local file, which the daemon reads and adds
     * as a picture entry after the message: an absolute or relative path,
     * or a `file:` URL. A web address is left for the person to open.
     */
    val isLocal: Boolean
        get() {
            val scheme = SCHEME.find(target)?.groupValues?.get(1)?.lowercase() ?: return true
            // `C:\shots\a.png` is a Windows path, not a one-letter scheme.
            return scheme.length == 1 || scheme == "file"
        }

    companion object {
        private val SCHEME = Regex("^([A-Za-z][A-Za-z0-9+.-]*):")

        /**
         * The picture link starting at [start] in [text], or null when none
         * does. Matches the daemon's `pictures::linked`: the caption is on
         * one line, and the target may hold balanced parentheses, `<…>`,
         * backslash escapes, and a quoted title.
         */
        fun at(text: String, start: Int): PictureLink? {
            if (!text.startsWith("![", start)) return null
            val mid = text.indexOf("](", start + 2)
            if (mid < 0) return null
            val caption = text.substring(start + 2, mid)
            if ('\n' in caption) return null
            val end = targetEnd(text, mid + 2)
            if (end < 0) return null
            var target = text.substring(mid + 2, end).trim()
            target = if (target.startsWith('<') && '>' in target) {
                target.substring(1, target.indexOf('>'))
            } else {
                target.split(Regex("\\s+"), limit = 2).first()
            }
            if (target.isBlank()) return null
            return PictureLink(end, caption, target)
        }

        /**
         * Where the `)` closing a link target that starts at [from] is, or -1,
         * as the daemon's `link_end` finds it: `<…>` only opens the target, and
         * a quote opens a title only after whitespace, so `it's.png` is a path.
         */
        private fun targetEnd(text: String, from: Int): Int {
            var depth = 0
            var angle = false
            var quote: Char? = null
            var afterSpace = false
            var i = from
            while (i < text.length) {
                val c = text[i]
                when {
                    c == '\n' -> return -1
                    c == '\\' -> {
                        i += 2
                        afterSpace = false
                        continue
                    }
                    quote != null -> if (c == quote) quote = null
                    angle -> angle = c != '>'
                    c == '<' && text.substring(from, i).isBlank() -> angle = true
                    (c == '"' || c == '\'') && afterSpace -> quote = c
                    c == '(' -> depth++
                    c == ')' -> if (depth == 0) return i else depth--
                }
                afterSpace = c.isWhitespace()
                i++
            }
            return -1
        }
    }
}
