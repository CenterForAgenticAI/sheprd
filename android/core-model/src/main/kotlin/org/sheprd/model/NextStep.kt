package org.sheprd.model

/**
 * The agent's suggested next messages: hidden `::next Commit and open a PR` lines in its
 * reply, best first, which the chat shows as buttons above the composer that send them.
 */
data class NextStep(
    /** The agent message carrying the suggestions; a dismissal is remembered per entry. */
    val entry: Long,
    /** One to [MAX_SUGGESTIONS] distinct suggestions, in the order written; the first is the main one. */
    val suggestions: List<String>,
) {
    /** The main suggestion. */
    val text: String get() = suggestions.first()

    companion object {
        const val DIRECTIVE = "::next"

        /** The most characters (Unicode code points) a suggestion may have; a longer one is dropped, not cut. */
        const val MAX_CHARS = 200

        /** The most suggestions a reply offers: its first distinct ones. */
        const val MAX_SUGGESTIONS = 3

        /**
         * Adds [suggestion] to [offered] when it is a valid suggestion (1 to [MAX_CHARS]
         * characters once trimmed), not already offered, and there is room left.
         */
        fun offer(offered: MutableList<String>, suggestion: String) {
            val text = suggestion.trim()
            if (text.isEmpty() || text.codePointCount(0, text.length) > MAX_CHARS) return
            if (offered.size < MAX_SUGGESTIONS && text !in offered) offered.add(text)
        }

        /** The valid, distinct [candidates] in order, at most [MAX_SUGGESTIONS]. */
        fun offered(candidates: List<String>): List<String> =
            mutableListOf<String>().also { list -> candidates.forEach { offer(list, it) } }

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
         * The suggestions of the transcript's latest agent message, unless the person sent a
         * message after it. Tool calls, thoughts, notices, and turn ends after it do not count.
         */
        fun latest(entries: List<Entry>): NextStep? {
            for (index in entries.indices.reversed()) {
                val entry = entries[index]
                when (val kind = entry.kind) {
                    is EntryKind.User -> return null
                    is EntryKind.Image -> if (kind.author == Author.USER) return null
                    is EntryKind.Agent ->
                        return AgentMessage.parse(kind.text).nextSteps.takeIf { it.isNotEmpty() }?.let { NextStep(entry.id, it) }
                    else -> Unit
                }
            }
            return null
        }

        /**
         * The suggestions the chat shows above its composer, or null: only when the turn ended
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

        /** The most actions an Android notification shows. */
        const val MAX_NOTIFICATION_ACTIONS = 3

        /**
         * How many of [offered] suggestions a finished turn's notification gives an action,
         * beside [otherActions] such as Reply and Open PR: the main suggestion comes first,
         * the other actions next, and the other suggestions take whatever room is left.
         */
        fun notificationSuggestions(offered: Int, otherActions: Int): Int {
            if (offered <= 0) return 0
            val room = (MAX_NOTIFICATION_ACTIONS - 1 - otherActions).coerceAtLeast(0)
            return minOf(offered, 1 + room)
        }

        /**
         * A finished turn's notification text with the suggestions its actions send, whole:
         * an action's title may not show it all, and a tap sends every word. The main one
         * reads "Next: …", each other one "Or: …".
         */
        fun notificationBody(body: String, next: String?): String = notificationBody(body, listOfNotNull(next))

        fun notificationBody(body: String, suggestions: List<String>): String =
            if (suggestions.isEmpty()) {
                body
            } else {
                body + suggestions.mapIndexed { index, text -> if (index == 0) "\nNext: $text" else "\nOr: $text" }
                    .joinToString("")
            }

        /**
         * The notification action's title: "↑ Commit and open a PR" when the suggestion fits,
         * else "↑ Send next step" for the main one ([index] 0) and "↑ Send suggestion 2" for
         * another, never a cut-short text whose hidden rest a tap would send.
         */
        fun actionTitle(next: String, index: Int = 0): String {
            val text = next.replace(Regex("\\s+"), " ").trim()
            return when {
                text.codePointCount(0, text.length) <= ACTION_TITLE_CHARS -> "↑ $text"
                index == 0 -> "↑ Send next step"
                else -> "↑ Send suggestion ${index + 1}"
            }
        }

        private val Transcript.isTurnEnded: Boolean
            get() = status == TranscriptStatus.Idle && !answering && permissions.isEmpty() && queued.isEmpty()
    }
}
