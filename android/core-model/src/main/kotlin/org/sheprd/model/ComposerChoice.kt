package org.sheprd.model

/** Both the + sheet and slash completion use the current chat's choices. */
data class ComposerChoice(
    val tab: Tab,
    val title: String,
    val detail: String,
    val insertion: String,
    val shortcut: TextShortcut? = null,
    /** The agent's or the computer's suggestion a Suggestions row brings back. */
    val suggestion: NextSuggestion? = null,
    /** Whether the chat still offers [suggestion], so a tap may act on it. */
    val current: Boolean = false,
    /** Whether acting on it runs a command in place of prompting the agent. */
    val runs: Boolean = false,
) {
    enum class Tab { Commands, Shortcuts, Skills, Suggestions }

    val opensSession get() = insertion.isEmpty()

    /** While a turn runs, the chat queues a command until it finishes. */
    val queuedDetail get() = listOf("Queued until this turn finishes", detail).filter { it.isNotEmpty() }.joinToString(" · ")

    /**
     * A slash query counts as a draft, so completing one always leaves the text editable.
     * An older suggestion may no longer apply, so it waits in the composer for review,
     * as does one no longer among [offered], what the chat offers at the tap.
     */
    fun sendsImmediately(draft: String, hasAttachments: Boolean, canSend: Boolean, offered: List<NextSuggestion> = emptyList()) =
        (shortcut != null || (current && suggestion in offered)) && canSend && draft.isEmpty() && !hasAttachments

    /** Codex accepts these two commands only as the whole prompt. */
    fun applyingTo(draft: String, agent: String, hasAttachments: Boolean = false): String? {
        val query = slashQuery(draft)
        if (tab == Tab.Commands && agent.equals("codex", ignoreCase = true) && (title == "/review" || title == "/compact")) {
            if (hasAttachments || !(draft.isBlank() || (query != null && matches(query, inline = true)))) return null
            return insertion
        }
        return when {
            // A suggestion never completes a slash query. Several combine one per line, as the card does.
            tab == Tab.Suggestions -> draft + (if (draft.isEmpty() || draft.endsWith("\n")) "" else "\n") + insertion
            query != null -> insertion
            shortcut != null -> shortcut.appendedTo(draft)
            else -> insertion + draft
        }
    }

    fun matches(query: String, inline: Boolean) =
        title.contains(query, ignoreCase = true) ||
            (tab == Tab.Skills && ':' in query && insertion.contains(query, ignoreCase = true)) ||
            (!inline && detail.contains(query, ignoreCase = true))

    companion object {
        fun slashQuery(draft: String): String? =
            if (draft.startsWith("/") && draft.indexOf('/', 1) < 0 && draft.none(Char::isWhitespace)) draft.drop(1) else null

        fun choices(commands: List<SlashCommand>, shortcuts: List<TextShortcut>, session: Boolean, model: Boolean) = buildList {
            val seen = mutableSetOf<String>()
            for (command in commands) {
                if (command.name.isEmpty() || !seen.add(command.name)) continue
                val skill = command.name.startsWith("skill:")
                val title = if (skill) command.name.removePrefix("skill:") else "/" + command.name
                val detail = listOfNotNull(command.hint, command.description).filter(String::isNotEmpty).joinToString(" · ")
                add(ComposerChoice(if (skill) Tab.Skills else Tab.Commands, title, detail, "/" + command.name + " "))
            }
            if (session && model && "model" !in seen) {
                add(ComposerChoice(Tab.Commands, "/model", "Change the model or reasoning effort", ""))
            }
            if (session && "status" !in seen) {
                add(ComposerChoice(Tab.Commands, "/status", "Check context and usage", ""))
            }
            shortcuts.forEach { add(ComposerChoice(Tab.Shortcuts, it.label, it.expansion, it.expansion, it)) }
        }

        /**
         * What [transcript] offers now, dismissed or not, including what the card above the
         * composer has no room for.
         */
        fun current(transcript: Transcript?, live: Recommendations?, shortcuts: TextShortcuts): NextStep? =
            NextStep.shown(transcript, composerEmpty = true, live = live, shortcuts = shortcuts, limit = NextStep.MAX_HISTORY)

        /**
         * The + sheet's Suggestions: what [transcript] offers now, dismissed or not, then what its
         * earlier replies suggested, [older] being the loaded entries right before it. Scans them
         * all, so take it when the sheet opens.
         */
        fun suggestions(
            transcript: Transcript, live: Recommendations?, shortcuts: TextShortcuts, older: List<Entry> = emptyList(),
        ): List<ComposerChoice> {
            val offer = current(transcript, live, shortcuts)
            val offered = offer?.let { NextSuggestion.resolve(it.suggestions, shortcuts) }.orEmpty()
            val texts = offered.mapTo(HashSet()) { it.text }
            fun row(step: NextSuggestion, current: Boolean, sent: Boolean) = ComposerChoice(
                Tab.Suggestions, step.label,
                listOfNotNull("Sent".takeIf { sent }, step.run ?: step.text.takeIf { step.shortcut != null }).joinToString(" · "),
                step.text, suggestion = step, current = current, runs = step.run != null && transcript.runsCommands,
            )
            return (offered.map { row(it, current = true, sent = false) } +
                NextStep.history(older + transcript.entries, shortcuts, offer?.entry).filter { it.first.text !in texts }
                    .map { (step, sent) -> row(step, current = false, sent = sent) }).take(NextStep.MAX_HISTORY)
        }

        /** Normalized agent key used to match cached chat commands across display names and ids. */
        fun agentCommandKey(agent: String?): String {
            val mark = AgentMark.named(agent)
            return if (mark == "generic") agent.orEmpty().trim().lowercase() else mark
        }

        /** Drops workspace-scoped skills (`skill:*`) when reusing commands outside the same project. */
        fun withoutSkills(commands: List<SlashCommand>): List<SlashCommand> =
            commands.filterNot { it.name.startsWith("skill:") }

        private fun normalizedPath(path: String?): String {
            val trimmed = path.orEmpty().trim()
            return if (trimmed.length > 1) trimmed.trimEnd('/').ifEmpty { "/" } else trimmed
        }

        /**
         * Splits [workspaces] into `(sameProject, otherProjects)` for [folder] and optional [repository].
         * When no project is known yet, all workspaces stay in `otherProjects` so project-only skills
         * are never offered blindly.
         */
        fun projectWorkspaces(
            workspaces: List<Home.Workspace>,
            folder: String?,
            repository: NewSources.Repository? = null,
        ): Pair<List<Home.Workspace>, List<Home.Workspace>> {
            val target = normalizedPath(folder)
            if (target.isEmpty() && repository == null) return emptyList<Home.Workspace>() to workspaces
            val direct = if (target.isEmpty()) emptyList() else workspaces.filter { normalizedPath(it.cwd) == target }
            val worktreeKeys = direct.mapNotNull { it.worktree?.key }.toSet()
            val repoKeys = buildSet {
                repository?.let { add("${it.host.lowercase()}/${it.owner.lowercase()}/${it.repo.lowercase()}") }
                direct.mapNotNull { it.github }.forEach {
                    add("${it.host.lowercase()}/${it.owner.lowercase()}/${it.name.lowercase()}")
                }
            }
            val same = workspaces.filter { ws ->
                (target.isNotEmpty() && normalizedPath(ws.cwd) == target) ||
                    (ws.worktree?.key != null && ws.worktree.key in worktreeKeys) ||
                    (ws.github != null && "${ws.github.host.lowercase()}/${ws.github.owner.lowercase()}/${ws.github.name.lowercase()}" in repoKeys)
            }
            val sameIds = same.mapTo(HashSet()) { it.id }
            return same to workspaces.filterNot { it.id in sameIds }
        }
    }
}
