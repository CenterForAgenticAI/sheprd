package org.sheprd.model

import kotlinx.serialization.Serializable

/** Ranked by the computer from the current checkout and this chat's rail. */
@Serializable
data class Recommendations(val hints: List<Hint>, val passed: Boolean) {
    @Serializable
    data class Hint(
        val key: String,
        val label: String,
        val shortcut: String? = null,
        /** The command following it runs, in place of prompting the agent. */
        val run: String? = null,
    )

    /** The live suggestions, then the [agent]'s; when those are [answers] to its question, they come first. */
    fun merge(agent: List<String>, answers: Boolean, hidden: Set<String>, shortcuts: TextShortcuts, limit: Int = NextStep.MAX_SUGGESTIONS): List<String> {
        fun resolved(step: String) = NextSuggestion.resolve(listOf(step), shortcuts).firstOrNull()?.let { step to it }
        val chips = agent.mapNotNull(::resolved).filterNot { (_, chip) -> passed && chip.label.equals("Fix CI", ignoreCase = true) }
        fun same(hint: Hint, chip: NextSuggestion) =
            hint.label.equals(chip.label, true) ||
                RunStep.merges(hint.label).let { it != null && it == RunStep.merges(chip.label) } || hint.shortcut.equals(chip.label, true)
        val live = hints
            .filterNot { hint -> hint.key in hidden || (answers && chips.any { (_, chip) -> same(hint, chip) }) }
            .mapNotNull { hint ->
                val shortcut = hint.shortcut?.let { name ->
                    shortcuts.shortcuts.firstOrNull { !it.isReserved && it.trigger.equals(name, ignoreCase = true) }
                }
                resolved(shortcut?.let { "shortcut:${it.id}" }
                    ?: hint.run?.let { RunStep.text(hint.label, it) } ?: hint.label)
            }
        val ranked = if (answers) chips + live else live + chips.filterNot { (_, chip) -> hints.any { same(it, chip) } }
        val result = mutableListOf<String>()
        // Two that send the same words are one, whatever they are called.
        ranked.distinctBy { (_, chip) -> chip.text }.forEach { (step, _) -> NextStep.offer(result, step, limit) }
        return result
    }
}

/**
 * The agent's suggested next messages: hidden `::next Commit and open a PR` lines in its
 * reply, best first, which the chat shows as buttons above the composer that send them.
 */
data class NextStep(
    /** The agent message carrying the suggestions; a dismissal is remembered per entry. */
    val entry: Long,
    /** One to [MAX_SUGGESTIONS] distinct suggestions, in the order written; the first is the main one. */
    val suggestions: List<String>,
    /** The person's words to edit separately from the suggestion that resumes work. */
    val stoppedPrompt: String? = null,
) {
    /** Keep offering the other rows only while this reply's draft is unchanged. */
    data class Draft(
        val entry: Long,
        private val picked: List<String> = emptyList(),
        val hintKeys: Set<String> = emptySet(),
    ) {
        val text = picked.joinToString("\n")

        fun add(choices: List<NextSuggestion>, live: Recommendations? = null) = Draft(
            entry,
            (picked + choices.map { it.text }).distinct(),
            hintKeys + live?.hints.orEmpty().map { it.key },
        )

        fun remaining(offer: NextStep, suggestions: List<NextSuggestion>): List<NextSuggestion> =
            if (entry != offer.entry) emptyList() else suggestions.filterNot { it.text in picked }
    }

    /** The main suggestion. */
    val text: String get() = suggestions.first()

    /**
     * Reads a reply line by line to tell whether it ends with a question (`next_step::Question`
     * on the computer): its last line of prose asks one, and no code or interaction block follows.
     * A bubble's text counts as prose, without its `:::`. The reader skips code fences itself and
     * gives each of their lines to [code]; [line] also tells indented code (four columns after a
     * blank line) from prose.
     */
    class Question {
        var asks = false
            private set
        private var blank = true
        private var indented = false
        private var form = false

        fun line(line: String) {
            if (line.isBlank()) {
                blank = true
                return
            }
            if (!form && (blank || indented) && columns(line) >= 4) {
                code()
                indented = true
                return
            }
            blank = false
            indented = false
            if (form) {
                form = !ChatDirective.closes(line)
                return
            }
            val answer = when (val directive = ChatDirective.of(line)) {
                is ChatDirective.Interaction -> {
                    form = true
                    false
                }
                is ChatDirective.Bubble -> NextStep.question(directive.text)
                null -> NextStep.question(ChatDirective.bubbleEnd(line) ?: line)
                else -> null
            }
            if (answer != null) asks = answer
        }

        fun code() {
            asks = false
            blank = false
            indented = false
        }

        /** How far [line] is indented, a tab reaching the next multiple of four. */
        private fun columns(line: String): Int {
            var width = 0
            for (c in line) {
                when (c) {
                    ' ' -> width += 1
                    '\t' -> width += 4 - width % 4
                    else -> return width
                }
            }
            return width
        }
    }

    companion object {
        const val DIRECTIVE = "::next"

        /** Closing marks that may follow a question's mark at a line's end. */
        private val CLOSERS = setOf('*', '_', ')', '"', '\'', '\u201D', '\u2019', '\u00BB')

        /**
         * How [text], one line of prose, bears on whether a reply ends with a question
         * (`next_step::question` on the computer): true when its last mark is `?` or `？`,
         * perhaps inside emphasis, parentheses or quotes, false for other prose, and null for a
         * blank line or one starting with `::`, which leave the answer to the lines before.
         */
        fun question(text: String): Boolean? {
            val trimmed = text.trim()
            val unindented = text.trimStart(' ')
            if (trimmed.isEmpty() || (text.length - unindented.length <= 3 && unindented.startsWith("::"))) return null
            val end = trimmed.trimEnd { it.isWhitespace() || it in CLOSERS }
            return end.endsWith('?') || end.endsWith('\uFF1F')
        }

        /**
         * Whether [text], an agent's reply, ends with a question ([Question]), skipping code
         * fences, including one opened beside a bubble's name.
         */
        fun asks(text: String): Boolean {
            if ('?' !in text && '\uFF1F' !in text) return false
            var fence: Pair<Char, Int>? = null
            val question = Question()
            for (raw in text.split('\n')) {
                val line = raw.removeSuffix("\r")
                val open = fence
                if (open != null) {
                    if (MarkdownBlock.closesFence(line, open.first, open.second)) fence = null
                    question.code()
                    continue
                }
                var opening = MarkdownBlock.parseFence(line)
                val bubble = ChatDirective.of(line) as? ChatDirective.Bubble
                if (opening == null && bubble != null && !bubble.closed) opening = MarkdownBlock.parseFence(bubble.text)
                if (opening != null) {
                    fence = opening.first to opening.second
                    question.code()
                } else {
                    question.line(line)
                }
            }
            return question.asks
        }

        /** The most characters (Unicode code points) a suggestion may have; a longer one is dropped, not cut. */
        const val MAX_CHARS = 200

        /** The most suggestions a reply offers: its first distinct ones. */
        const val MAX_SUGGESTIONS = 3

        /**
         * Adds [suggestion] to [offered] when it is a valid suggestion (1 to [MAX_CHARS]
         * characters once trimmed), not already offered, and there is room left.
         */
        fun offer(offered: MutableList<String>, suggestion: String, limit: Int = MAX_SUGGESTIONS) {
            val text = suggestion.trim()
            if (text.isEmpty() || text.codePointCount(0, text.length) > MAX_CHARS) return
            if (offered.size < limit && text !in offered) offered.add(text)
        }

        /** The valid, distinct [candidates] in order, at most [MAX_SUGGESTIONS]. */
        fun offered(candidates: List<String>): List<String> =
            mutableListOf<String>().also { list -> candidates.forEach { offer(list, it) } }

        /**
         * For a `::next` directive line, its suggestion: empty when the line has no text or
         * too long a text, as the line is still hidden. Null for any other line. Like every
         * directive, the line is indented by three spaces at most, and no tab. Agents also write
         * `::next[suggestion]`, as they do `::button[label]`; one the line does not end by
         * closing suggests nothing.
         */
        fun fromLine(line: String): String? {
            val trimmed = directiveLine(line) ?: return null
            if (!trimmed.startsWith(DIRECTIVE)) return null
            val rest = trimmed.substring(DIRECTIVE.length)
            if (rest.isEmpty()) return ""
            val text = when (rest[0]) {
                '[' -> if (rest.length > 1 && rest.endsWith(']')) rest.substring(1, rest.length - 1).trim() else ""
                ' ', '\t' -> rest.trim()
                else -> return null
            }
            return if (text.codePointCount(0, text.length) <= MAX_CHARS) text else ""
        }

        /**
         * The suggestions of the transcript's latest agent message, unless the person sent a
         * message after it. Tool calls, thoughts, notices, and turn ends after it do not count.
         */
        fun latest(entries: List<Entry>): NextStep? =
            lastReply(entries)?.first?.takeIf { it.suggestions.isNotEmpty() }

        /**
         * The suggestions [text]'s `::next` lines offer, without parsing its Markdown. Agrees with
         * [AgentMessage.nextSteps].
         */
        internal fun steps(text: String): List<String> {
            if (DIRECTIVE !in text) return emptyList()
            var fence: Pair<Char, Int>? = null
            val offered = mutableListOf<String>()
            for (raw in text.split('\n')) {
                val line = raw.removeSuffix("\r")
                val open = fence
                if (open != null) {
                    if (MarkdownBlock.closesFence(line, open.first, open.second)) fence = null
                    continue
                }
                val bubble = ChatDirective.of(line) as? ChatDirective.Bubble
                // Text beside a bubble's name may open a fence itself.
                fence = MarkdownBlock.parseFence(if (bubble?.closed == false) bubble.text else line)
                    ?.let { it.first to it.second }
                if (fence == null) fromLine(line)?.let { offer(offered, it) }
            }
            return offered
        }

        /** The most suggestions [history] keeps. */
        internal const val MAX_HISTORY = 100

        /**
         * What the loaded messages suggested, newest reply first, each reply's in the order written,
         * repeats dropped (`next_steps::history` on the computer), and whether the person's next
         * message was exactly that one. Scans every entry, so take it on demand. Leaves
         * out [offered], the entry whose suggestions the chat offers now.
         */
        internal fun history(entries: List<Entry>, shortcuts: TextShortcuts, offered: Long? = null): List<Pair<NextSuggestion, Boolean>> {
            val rows = mutableListOf<Pair<NextSuggestion, Boolean>>()
            val seen = mutableSetOf<String>()
            // A reply can span several entries, all followed by the same prompt.
            var prompt: String? = null
            for (entry in entries.asReversed()) {
                when (val kind = entry.kind) {
                    is EntryKind.User -> prompt = kind.text
                    is EntryKind.Image -> if (kind.author == Author.USER) prompt = null
                    is EntryKind.Agent -> if (entry.id != offered) for (step in NextSuggestion.resolve(steps(kind.text), shortcuts)) {
                        if (!seen.add(step.text)) continue
                        rows += step to (step.text == prompt)
                        if (rows.size == MAX_HISTORY) return rows
                    }
                    else -> Unit
                }
            }
            return rows
        }

        /** The latest agent message's suggestions, perhaps none, and its text. */
        private fun lastReply(entries: List<Entry>): Pair<NextStep, String>? {
            for (index in entries.indices.reversed()) {
                val entry = entries[index]
                when (val kind = entry.kind) {
                    is EntryKind.User -> return null
                    is EntryKind.Image -> if (kind.author == Author.USER) return null
                    is EntryKind.Agent ->
                        return NextStep(entry.id, AgentMessage.parse(kind.text).nextSteps) to kind.text
                    else -> Unit
                }
            }
            return null
        }

        /**
         * The suggestions the chat shows above its composer, or null: only when the turn ended
         * (idle, nothing asked, only held follow-ups after a stop), the chat takes prompts, the composer is empty
         * and not dictating, and the person has not dismissed this entry's suggestion. They come
         * after [live]'s, unless the reply ends with a question they answer, at most [limit] in all.
         * After the person stopped a turn, perhaps by a stray tap, or while an agent that took over
         * waits for a prompt to receive the conversation, it is [CONTINUING] alone, as on the computer.
         */
        fun shown(
            transcript: Transcript?,
            composerEmpty: Boolean,
            dictating: Boolean = false,
            dismissedEntry: Long? = null,
            live: Recommendations? = null,
            hidden: Set<String> = emptySet(),
            shortcuts: TextShortcuts = TextShortcuts(),
            limit: Int = MAX_SUGGESTIONS,
            // The composer supplies the fleet library's full update reader.
            isAutomatic: (String) -> Boolean = { false },
        ): NextStep? {
            if (transcript == null || !composerEmpty || dictating) return null
            if (!transcript.isTurnEnded || transcript.readOnly) return null
            continues(transcript)?.let { (index, waits) ->
                val entry = transcript.entries[index]
                if (!waits || entry.id == dismissedEntry) return null
                if (entry.kind is EntryKind.TurnEntry) {
                    val prompt = stoppedPrompt(transcript.entries, index)?.takeUnless(isAutomatic)
                    return NextStep(entry.id, listOf(CONTINUING), prompt)
                }
                return if (transcript.queued.isEmpty()) NextStep(entry.id, listOf(CONTINUING)) else null
            }
            if (transcript.queued.isNotEmpty()) return null
            val (reply, text) = lastReply(transcript.entries) ?: return null
            val agent = if (reply.entry == dismissedEntry) emptyList() else reply.suggestions
            val steps = live?.merge(agent, agent.isNotEmpty() && asks(text), hidden, shortcuts, limit) ?: agent
            return if (steps.isEmpty()) null else NextStep(reply.entry, steps)
        }

        /** The prompt to carry on with, the computer's `chat-next-continue`. */
        const val CONTINUING = "Continue where you left off"

        /**
         * The stopped turn or handoff since the last message, if any, and whether the chat's agent
         * waits to continue from it: a handoff to an agent since switched away from is not its own.
         */
        private fun continues(transcript: Transcript): Pair<Int, Boolean>? {
            for (index in transcript.entries.indices.reversed()) {
                when (val kind = transcript.entries[index].kind) {
                    is EntryKind.User, is EntryKind.Agent -> return null
                    is EntryKind.Image -> if (kind.author == Author.USER) return null
                    is EntryKind.TurnEntry -> if (kind.end == TurnEnd.CANCELLED) return index to true
                    is EntryKind.NoticeEntry -> tookOver(kind)?.let { return index to (it == transcript.agent) }
                    else -> Unit
                }
            }
            return null
        }

        /** Stop at the first prompt or turn boundary. Strip only file captions, as in assist::typed. */
        private fun stoppedPrompt(entries: List<Entry>, end: Int): String? {
            for (index in end - 1 downTo 0) {
                when (val kind = entries[index].kind) {
                    is EntryKind.User -> {
                        val text = kind.text
                        if (kind.guest != null) return null
                        var length = text.length
                        for (file in 0 until kind.files) {
                            val line = text.lastIndexOf('\n', length - 1) + 1
                            if (!text.startsWith("📎 ", line)) break
                            if (line == 0) return null
                            length = line - 1
                        }
                        return text.substring(0, length).takeIf { it.isNotBlank() }
                    }
                    is EntryKind.TurnEntry -> return null
                    is EntryKind.NoticeEntry -> if (tookOver(kind) != null) return null
                    else -> Unit
                }
            }
            return null
        }

        /**
         * The agent [notice] says took over the conversation, which it is handed with the next
         * prompt. The computer sends phones a handoff as this notice (`HandedOver::notice_text`,
         * whose test keeps the words).
         */
        private fun tookOver(notice: EntryKind.NoticeEntry): String? {
            val said = " continues this conversation and gets "
            if (notice.level != NoticeLevel.INFO || said !in notice.text) return null
            return notice.text.substringBefore(said)
                .takeIf { " with your next prompt" in notice.text.substringAfter(said) }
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
            get() = status == TranscriptStatus.Idle && !answering && permissions.isEmpty() && queued.all { it.held }
    }
}
