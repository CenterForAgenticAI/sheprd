package org.sheprd.model

import java.net.URI
import kotlinx.serialization.Serializable

object VideoSource {
    private val extensions = setOf("mp4", "mov", "m4v", "webm")

    fun isFile(path: String): Boolean = path.substringAfterLast('.', "").lowercase() in extensions

    fun isStream(url: String): Boolean {
        val uri = runCatching { URI(url) }.getOrNull() ?: return false
        if (!uri.scheme.equals("https", ignoreCase = true) || uri.host.isNullOrEmpty() || uri.userInfo != null) return false
        return isFile(uri.path) || uri.path.endsWith(".m3u8", ignoreCase = true)
    }
}

/**
 * A video an agent linked alone in a paragraph. Its [path] is only matched
 * against Library metadata, never opened; [shared] is a copy published with
 * `sheprd phone share`. One of the two is set.
 */
@ConsistentCopyVisibility
data class ChatVideo private constructor(
    private val path: String?,
    val shared: SharedFileLink?,
    /** The file's name. */
    val name: String,
    /** What the agent called it, else the file's name. */
    val title: String,
    /** The link's quoted title. */
    val detail: String?,
) {
    /** The lookup of a file the chat sent; null for a published copy, which its link names. */
    fun request(pane: String, epoch: String, entry: Long): ChatVideoRequest? =
        path?.let { ChatVideoRequest(pane, epoch, entry, it) }

    companion object {
        private val ESCAPED = Regex("""\\([!-/:-@\[-`{-~])""")

        fun from(block: MarkdownBlock): ChatVideo? {
            if (block !is MarkdownBlock.Paragraph) return null
            // Agents also write a video as they would a picture.
            val text = if (block.text.startsWith("![")) block.text.drop(1) else block.text
            if (!text.startsWith('[') || !text.endsWith(')') || text.length > 8192 || '\n' in text) return null
            val split = text.indexOf(']')
            if (split < 0 || !text.startsWith("](", split)) return null
            val inside = text.substring(split + 2, text.lastIndex)
            val angled = inside.startsWith('<')
            val end = if (angled) inside.indexOf('>') else inside.indexOfFirst(Char::isWhitespace).takeIf { it >= 0 } ?: inside.length
            if (end < 0) return null
            val target = inside.substring(if (angled) 1 else 0, end)
            val detail = quoted(inside.substring(if (angled) end + 1 else end)) ?: return null
            if ('<' in target || '>' in target || (!angled && "](" in target)) return null
            val shared = SharedFileLink.parse(target)
            if (shared == null && (!target.startsWith('/') || target.startsWith("//"))) return null
            val name = shared?.filename ?: target.substringAfterLast('/')
            if (!VideoSource.isFile(name)) return null
            return ChatVideo(
                path = target.takeIf { shared == null },
                shared = shared,
                name = name,
                title = plain(text.substring(1, split)).ifEmpty { name },
                detail = detail.ifEmpty { null },
            )
        }

        /** A link's title after its target: empty without one, null when what is there is not a title. */
        private fun quoted(rest: String): String? {
            val text = rest.trim()
            if (text.isEmpty()) return ""
            val quote = text.first()
            if (!rest.first().isWhitespace() || text.length < 2 || (quote != '"' && quote != '\'') || text.last() != quote) return null
            return plain(text.substring(1, text.lastIndex))
        }

        /** [text] without Markdown's backslash escapes of punctuation. */
        private fun plain(text: String) = ESCAPED.replace(text) { it.groupValues[1] }.trim()
    }
}

@Serializable
data class ChatVideoRequest(val pane: String, val epoch: String, val entry: Long, val path: String)
