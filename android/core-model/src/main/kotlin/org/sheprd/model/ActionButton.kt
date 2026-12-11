package org.sheprd.model

/**
 * An action button an agent puts in its reply, written as a line of its own:
 *
 * ```text
 * The Android build is ready.
 * ::button[Install with OTA](https://example.com/ota/abc)
 * ::button[Open the PR](https://github.com/o/r/pull/1)
 * ```
 *
 * Consecutive button lines, blank lines between them allowed, draw as one row; the first is the
 * primary one. A tap opens the link as the same link in prose would. Mirrors
 * `crates/sheprd-chat-protocol/src/action_button.rs`.
 */
data class ActionButton(
    /** Trimmed, 1 to [MAX_LABEL_CHARS] characters, without brackets or control characters. */
    val label: String,
    /** Trimmed, 1 to [MAX_URL_BYTES] UTF-8 bytes, without whitespace, control characters, or parentheses. */
    val url: String,
) {
    /** The button as an ordinary Markdown link, for where no button is drawn. */
    val markdown: String get() = "[$label]($url)"

    companion object {
        /** The most characters (code points) a label may have; a longer one is not a button. */
        const val MAX_LABEL_CHARS = 40

        /** The most UTF-8 bytes a destination may have. */
        const val MAX_URL_BYTES = 2_048

        /** The most buttons a reply draws; later button lines show as links. */
        const val MAX_BUTTONS = 8

        private const val PREFIX = "::button["

        /**
         * The button [line] draws: indented by three spaces at most and no tab, then
         * `::button[label](url)` and nothing after it but spaces. Null for any other line.
         */
        fun fromLine(line: String): ActionButton? {
            val trimmed = line.trimStart(' ')
            if (line.length - trimmed.length > 3 || trimmed.startsWith('\t')) return null
            val body = trimmed.trimEnd()
            if (!body.startsWith(PREFIX)) return null
            val rest = body.substring(PREFIX.length)
            val split = rest.indexOf("](")
            if (split < 0) return null
            val tail = rest.substring(split + 2)
            if (!tail.endsWith(')')) return null
            val label = rest.substring(0, split).trim()
            val url = tail.dropLast(1).trim()
            val labelChars = label.codePointCount(0, label.length)
            val labelOk = labelChars in 1..MAX_LABEL_CHARS &&
                label.codePoints().noneMatch { Character.isISOControl(it) || it == '['.code || it == ']'.code }
            val urlOk = url.toByteArray(Charsets.UTF_8).size in 1..MAX_URL_BYTES &&
                url.codePoints().noneMatch {
                    Character.isWhitespace(it) || Character.isSpaceChar(it) || Character.isISOControl(it) ||
                        it == '('.code || it == ')'.code
                }
            return if (labelOk && urlOk) ActionButton(label, url) else null
        }

        private val inline = Regex("""::button\[[^\[\]\n]*]\([^()\s]*\)""")

        /** [text] with each button written in it, even mid-line, replaced by its label, for one-line excerpts. */
        internal fun labelsIn(text: String): String =
            inline.replace(text) { match -> fromLine(match.value)?.label ?: match.value }
    }
}
