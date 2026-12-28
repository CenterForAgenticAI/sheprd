package org.sheprd.model

/**
 * A suggestion that runs a command instead of prompting the agent: its [label], then the command
 * as a shell shows it, in backticks, as in ``Merge PR #830 `$ gh pr merge 830 --merge` ``.
 * Mirrors the computer's `sheprd_chat_protocol::run_step`, which checks the command again.
 */
data class RunStep(val label: String, val line: String) {
    companion object {
        private const val MARK = " `$ "
        private val MERGE = Regex("merge +(?:the )?(?:pull request |pr )?#([0-9]+)")
        private val HIDDEN = setOf(
            CharCategory.CONTROL, CharCategory.FORMAT,
            CharCategory.LINE_SEPARATOR, CharCategory.PARAGRAPH_SEPARATOR,
        )

        /** [text], a suggestion, when it runs a command. */
        fun of(text: String): RunStep? {
            val trimmed = text.trim()
            val mark = trimmed.indexOf(MARK)
            if (mark < 0 || !trimmed.endsWith('`') || trimmed.length <= mark + MARK.length) return null
            val label = trimmed.substring(0, mark).trim()
            val line = trimmed.substring(mark + MARK.length, trimmed.length - 1).trim()
            if (label.isEmpty() || line.isEmpty() || '`' in line || line.any { it.category in HIDDEN }) return null
            return RunStep(label, line)
        }

        /** [label] and [line] as a suggestion's text, or null when it is too long to offer. */
        fun text(label: String, line: String): String? = "$label$MARK$line`"
            .takeIf { it.codePointCount(0, it.length) <= NextStep.MAX_CHARS && of(it) != null }

        /** The pull request [label] says to merge and nothing more, such as `Merge PR #830` or `Merge #830`. */
        fun merges(label: String): Int? =
            MERGE.matchEntire(label.trim().lowercase())?.groupValues?.get(1)?.toIntOrNull()
    }
}
