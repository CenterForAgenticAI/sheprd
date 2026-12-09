package org.sheprd.model

/** One styled run of an agent row's one-line title or preview. */
data class RowSpan(
    val text: String,
    val bold: Boolean = false,
    val italic: Boolean = false,
    val code: Boolean = false,
    val link: Boolean = false,
)

/**
 * Inline Markdown for list rows, mirroring iOS `RowMarkdown`: `**bold**`,
 * `*italic*`, `` `code` ``, `[label](url)`, and bare `http(s)://` URLs lose
 * their marks and keep their look; a heading flattened onto the line loses
 * its `#`s. Rows open their chat on tap, so links are only coloured, never
 * followed. Unmatched marks stay as typed, and a link the sender cut short
 * (`[PR #1](https://gith`) still shows just its label.
 */
object RowMarkdown {
    /**
     * A row shows a few lines at most, so only this much is parsed: a guest's
     * prompt can carry kilobytes of untrusted text, and unmatched marks make
     * the scan quadratic.
     */
    const val MAX_CHARS = 400

    fun spans(text: String): List<RowSpan> {
        val out = mutableListOf<RowSpan>()
        val shown = if (text.length > MAX_CHARS) text.take(MAX_CHARS).trimEnd() + "…" else text
        parse(shown, bold = false, italic = false, out = out)
        return out
    }

    /** The row's words without their marks, as a screen reader should say them. */
    fun plain(text: String): String = spans(text).joinToString("") { it.text }

    private val urlTail = charArrayOf('.', ',', ';', ':', '!', '?', ')', '"', '\'')

    private fun parse(text: String, bold: Boolean, italic: Boolean, out: MutableList<RowSpan>) {
        val plain = StringBuilder()
        fun flush() {
            if (plain.isNotEmpty()) out += RowSpan(plain.toString(), bold = bold, italic = italic)
            plain.clear()
        }
        fun span(value: String, code: Boolean = false, link: Boolean = false) {
            flush()
            out += RowSpan(value, bold = bold, italic = italic, code = code, link = link)
        }

        var i = 0
        while (i < text.length) {
            val c = text[i]
            val next = when {
                c == '\\' && i + 1 < text.length && isPunctuation(text[i + 1]) -> {
                    // `\*` is a literal star, never a mark.
                    plain.append(text[i + 1])
                    i + 2
                }
                c == '#' && (i == 0 || text[i - 1].isWhitespace()) -> {
                    // A heading flattened onto the line keeps its words, not its `###`.
                    var end = i
                    while (end < text.length && text[end] == '#') end++
                    if (end - i <= 6 && end < text.length && text[end] == ' ') end + 1 else null
                }
                c == '`' -> {
                    val end = text.indexOf('`', i + 1)
                    if (end > i + 1) end.also { span(text.substring(i + 1, it), code = true) } + 1 else null
                }
                text.startsWith("**", i) || text.startsWith("__", i) -> {
                    val end = closer(text, text.substring(i, i + 2), i + 2)
                    if (end > i + 2 && wraps(text, i + 2, end) && (c == '*' || atWordEdges(text, i, end + 1))) {
                        flush()
                        parse(text.substring(i + 2, end), bold = true, italic = italic, out = out)
                        end + 2
                    } else {
                        null
                    }
                }
                c == '*' || c == '_' -> {
                    val end = closer(text, c.toString(), i + 1)
                    if (end > i + 1 && wraps(text, i + 1, end) && (c == '*' || atWordEdges(text, i, end))) {
                        flush()
                        parse(text.substring(i + 1, end), bold = bold, italic = true, out = out)
                        end + 1
                    } else {
                        null
                    }
                }
                c == '[' || (c == '!' && text.startsWith("![", i)) -> link(text, if (c == '!') i + 1 else i)?.let { (label, end) ->
                    // A picture shows its caption, as the chat does; a link its label.
                    if (c == '!') {
                        flush()
                        plain.append(label)
                    } else {
                        span(label, link = true)
                    }
                    end
                }
                (text.startsWith("https://", i) || text.startsWith("http://", i)) &&
                    (i == 0 || !text[i - 1].isLetterOrDigit()) -> {
                    var end = i
                    while (end < text.length && !text[end].isWhitespace()) end++
                    while (end > i && text[end - 1] in urlTail) end--
                    span(text.substring(i, end), link = true)
                    end
                }
                else -> null
            }
            if (next != null) {
                i = next
            } else {
                plain.append(c)
                i++
            }
        }
        flush()
    }

    /**
     * Where `mark` next closes emphasis from `from`, or -1: escaped characters
     * and code spans are skipped, so `` **a `**` b** `` stays one bold run.
     */
    private fun closer(text: String, mark: String, from: Int): Int {
        var j = from
        while (j < text.length) {
            when {
                text[j] == '\\' -> j += 2
                text[j] == '`' -> {
                    val end = text.indexOf('`', j + 1)
                    j = if (end > j + 1) end + 1 else j + 1
                }
                text.startsWith(mark, j) -> return j
                else -> j++
            }
        }
        return -1
    }

    private fun isPunctuation(c: Char): Boolean = c.code < 128 && !c.isLetterOrDigit() && !c.isWhitespace()

    /** Emphasis hugs its words: `* not *` stays as typed. */
    private fun wraps(text: String, start: Int, end: Int): Boolean =
        !text[start].isWhitespace() && !text[end - 1].isWhitespace()

    /** `_` marks open after and close before a non-word character, so snake_case stays whole. */
    private fun atWordEdges(text: String, open: Int, closeLast: Int): Boolean =
        (open == 0 || !isWord(text[open - 1])) &&
            (closeLast + 1 >= text.length || !isWord(text[closeLast + 1]))

    private fun isWord(c: Char): Boolean = c.isLetterOrDigit() || c == '_'

    /** `[label](target)` at `open`: the label and the index after the link. */
    private fun link(text: String, open: Int): Pair<String, Int>? {
        val mid = text.indexOf("](", open + 1)
        if (mid <= open + 1) return null
        val label = text.substring(open + 1, mid)
        if ('[' in label) return null
        // The target's own balanced parentheses (`wiki/Foo_(bar)`) are part of it.
        var depth = 0
        var j = mid + 2
        while (j < text.length) {
            when (text[j]) {
                // An escaped `\(` or `\)` is the target's own character.
                '\\' -> j++
                '(' -> depth++
                ')' -> if (depth == 0) return if (j > mid + 2) label to j + 1 else null else depth--
                else -> if (text[j].isWhitespace()) return null
            }
            j++
        }
        // Cut short before its `)`: the rest of the line is the target.
        return if (j > mid + 2) label to text.length else null
    }
}
