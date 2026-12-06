package org.sheprd.model

/**
 * The agent's suggested next message: a hidden `::next Commit and open a PR` line in its
 * reply, which the chat shows as one button above the composer that sends it.
 */
data class NextStep(
    /** The agent message carrying the suggestion; a dismissal is remembered per entry. */
    val entry: Long,
    val text: String,
) {
    companion object {
        const val DIRECTIVE = "::next"

        /** The most characters (Unicode code points) a suggestion may have; a longer one is dropped, not cut. */
        const val MAX_CHARS = 200

        /**
         * For a `::next` directive line, its suggestion: empty when the line has no text or
         * too long a text, as the line is still hidden. Null for any other line. Like every
         * directive, the line is indented by three spaces at most, and no tab.
         */
        fun fromLine(line: String): String? {
            val trimmed = directiveLine(line) ?: return null
            if (!trimmed.startsWith(DIRECTIVE)) return null
            val rest = trimmed.substring(DIRECTIVE.length)
            if (rest.isEmpty()) return ""
            if (rest[0] != ' ' && rest[0] != '\t') return null
            val text = rest.trim()
            return if (text.codePointCount(0, text.length) <= MAX_CHARS) text else ""
        }

        /**
         * The suggestion of the transcript's latest agent message, unless the person sent a
         * message after it. Tool calls, thoughts, notices, and turn ends after it do not count.
         */
        fun latest(entries: List<Entry>): NextStep? {
            for (index in entries.indices.reversed()) {
                val entry = entries[index]
                when (val kind = entry.kind) {
                    is EntryKind.User -> return null
                    is EntryKind.Image -> if (kind.author == Author.USER) return null
                    is EntryKind.Agent -> return AgentMessage.parse(kind.text).next?.let { NextStep(entry.id, it) }
                    else -> Unit
                }
            }
            return null
        }

        /**
         * The suggestion the chat shows above its composer, or null: only when the turn ended
         * (idle, nothing asked, nothing queued), the chat takes prompts, the composer is empty
         * and not dictating, and the person has not dismissed this entry's suggestion.
         */
        fun shown(
            transcript: Transcript?,
            composerEmpty: Boolean,
            dictating: Boolean = false,
            dismissedEntry: Long? = null,
        ): NextStep? {
            if (transcript == null || !composerEmpty || dictating) return null
            if (!transcript.isTurnEnded || transcript.readOnly) return null
            return latest(transcript.entries)?.takeIf { it.entry != dismissedEntry }
        }

        /** The most characters a notification action's title shows before it would be cut. */
        const val ACTION_TITLE_CHARS = 40

        /**
         * A finished turn's notification text with the suggestion its action sends, whole:
         * the action's title may not show it all, and a tap sends every word.
         */
        fun notificationBody(body: String, next: String?): String =
            if (next == null) body else "$body\nNext: $next"

        /**
         * The notification action's title: "↑ Commit and open a PR" when the suggestion fits,
         * else "↑ Send next step", never a cut-short text whose hidden rest a tap would send.
         */
        fun actionTitle(next: String): String {
            val text = next.replace(Regex("\\s+"), " ").trim()
            return if (text.codePointCount(0, text.length) <= ACTION_TITLE_CHARS) "↑ $text" else "↑ Send next step"
        }

        private val Transcript.isTurnEnded: Boolean
            get() = status == TranscriptStatus.Idle && !answering && permissions.isEmpty() && queued.isEmpty()
    }
}
