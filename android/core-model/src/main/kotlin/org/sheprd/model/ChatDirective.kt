package org.sheprd.model

/**
 * What one line of an agent's reply, outside code, is as a chat directive. This is the grammar
 * of `sheprd_chat_protocol::directive` on the computer, and the shared
 * `Fixtures/chat_directives.json` holds the Rust, Swift, and Kotlin readers to the same cases.
 * Each reader skips code fences itself.
 *
 * Agents do not always write a bubble as its own three lines, so two slips still play: a second
 * effect name picks the effect (`:::slam loud`), and the text and its closing `:::` may share the
 * opening's line (`:::loud Rotate the key. :::`) or end the text's last line.
 */
sealed class ChatDirective {
    /** `::confetti`: a screen effect. */
    data class Screen(val effect: ScreenEffect) : ChatDirective()

    /** `::cue yubikey`: a cue, by the name written, which a reader checks. */
    data class Cue(val name: String) : ChatDirective()

    /** `:::slam`: a bubble's opening, any text after its name, and whether the line ends it too. */
    data class Bubble(val effect: BubbleEffect, val text: String, val closed: Boolean) : ChatDirective()

    /** `:::modal Title`: an interaction block's opening. */
    data class Interaction(val kind: InteractionDirective, val title: String) : ChatDirective()

    /** `:::`: the end of a block. */
    data object Close : ChatDirective()

    companion object {
        /**
         * What [line] is when it is a directive: indented by three spaces at most and no tab.
         * `null` for prose, and for a name no reader knows.
         */
        fun of(line: String): ChatDirective? {
            val trimmed = directiveLine(line) ?: return null
            if (trimmed.startsWith(":::")) {
                val block = trimmed.drop(3)
                if (block.isEmpty()) return Close
                val (name, rest) = word(block)
                InteractionDirective.entries.firstOrNull { it.wire == name }?.let {
                    return Interaction(it, rest)
                }
                var effect = bubbleNamed(name) ?: return null
                var text = rest
                val (second, after) = word(text)
                bubbleNamed(second)?.let {
                    effect = it
                    text = after
                }
                val before = ends(text)
                return if (before != null) Bubble(effect, before, true) else Bubble(effect, text, false)
            }
            if (!trimmed.startsWith("::")) return null
            val name = trimmed.drop(2)
            ScreenEffect.entries.firstOrNull { it.wire == name }?.let { return Screen(it) }
            if (!name.startsWith("cue")) return null
            val cue = name.drop(3)
            if (cue.firstOrNull().let { it != ' ' && it != '\t' }) return null
            val written = cue.trim(' ', '\t')
            return if (written.isEmpty()) null else Cue(written)
        }

        /** Whether [line] is the bare `:::` that ends an interaction block. */
        fun closes(line: String): Boolean = line.trim() == ":::"

        /**
         * Where a bubble ends on [line], a line inside it: `""` for a bare `:::`, the text before
         * it for a line that ends with ` :::`, and `null` for a line the bubble goes on past.
         */
        fun bubbleEnd(line: String): String? = if (closes(line)) "" else ends(line.trimEnd())

        private fun bubbleNamed(name: String): BubbleEffect? = BubbleEffect.entries.firstOrNull { it.wire == name }

        /** [text] before a closing `:::` that ends it after a space, trimmed. */
        private fun ends(text: String): String? {
            if (text == ":::") return ""
            if (!text.endsWith(":::")) return null
            val before = text.dropLast(3)
            val last = before.lastOrNull()
            return if (last == ' ' || last == '\t') before.trimEnd() else null
        }

        /** [text]'s first word, and the rest of it trimmed. */
        private fun word(text: String): Pair<String, String> {
            val start = text.trimStart(' ', '\t')
            val space = start.indexOfFirst { it == ' ' || it == '\t' }
            return if (space < 0) start to "" else start.substring(0, space) to start.substring(space).trim(' ', '\t')
        }
    }
}
