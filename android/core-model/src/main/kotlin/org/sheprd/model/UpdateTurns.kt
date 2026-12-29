package org.sheprd.model

import kotlinx.serialization.Serializable

/**
 * An update Sheprd sent on one line, with how it reads at a glance, as
 * `sheprd_chat_protocol::Digest` sums it up: for a chat's row and the line
 * between two turns. Kinds and marks stay as sent, so one a newer computer
 * added reads as neither.
 */
@Serializable
data class UpdateDigest(
    /** `pull_requests`, `workers`, `cpu`, `memory`, `disk`, or `move`. */
    val kind: String = "",
    /** `passed`, `failed`, or `note`. */
    val mark: String = "",
    val text: String = "",
    /** Set when it only says that some checks passed while others run. */
    val passing: Passing? = null,
) {
    @Serializable
    data class Passing(
        val subject: String,
        val count: Int,
        /** The same with their repositories; empty from an older computer. */
        val about: String = "",
    ) {
        /** Only updates about the same pull requests gather. */
        internal val key: String get() = about.ifEmpty { subject }
    }

    val passed: Boolean get() = mark == "passed"
    val failed: Boolean get() = mark == "failed"
}

/** The line a turn an update woke starts with, in place of a prompt the person never wrote. */
data class UpdateLine(
    val digest: UpdateDigest,
    /** Earlier turns that said only that more checks passed, under this one line or, once [isOpen], above it. */
    val earlier: Int = 0,
    val isOpen: Boolean = false,
    /** Every turn it gathers, its own too: what hiding them again closes. */
    val run: Set<Long> = emptySet(),
    /** When the first and the last of its turns ended, in Unix milliseconds. */
    val fromMs: Long? = null,
    val toMs: Long? = null,
    /** The entries of the turns folded under it. */
    val folded: Set<Long> = emptySet(),
)

/**
 * A chat's turns with those updates woke told apart, and runs of them that
 * say only that more checks passed folded into the last, as iOS `UpdateTurns`.
 */
class UpdateTurns(
    source: List<ChatTurn>,
    /** Runs shown in full, by the prompt of one of their turns: one that grew since stays open. */
    private val opened: Set<Long> = emptySet(),
    folds: Boolean = true,
    digest: (EntryKind.User) -> UpdateDigest?,
) {
    /** The line each update's turn starts with, by the turn's id. */
    val lines: Map<Long, UpdateLine>

    /** Turns whose line says all their footer would. */
    val plain: Set<Long>
    val turns: List<ChatTurn>

    init {
        val lines = mutableMapOf<Long, UpdateLine>()
        val plain = mutableSetOf<Long>()
        val turns = mutableListOf<ChatTurn>()
        val run = mutableListOf<ChatTurn>()
        var checks: UpdateDigest.Passing? = null
        // Whether the turn before ended, so the next prompt starts one of its own rather than joining it.
        var ended = true

        fun close() {
            val last = run.lastOrNull()
            if (last != null && run.size > 1) {
                val isOpen = run.any { it.id in opened }
                val line = lines.getValue(last.id).copy(
                    earlier = run.size - 1,
                    isOpen = isOpen,
                    run = run.mapTo(mutableSetOf()) { it.id },
                    fromMs = run.firstNotNullOfOrNull { it.summary?.endedMs },
                )
                if (isOpen) {
                    lines[last.id] = line
                } else {
                    val count = run.sumOf { lines[it.id]?.digest?.passing?.count ?: 0 }
                    val hidden = run.dropLast(1)
                    lines[last.id] = line.copy(
                        digest = line.digest.copy(text = "${checks?.subject} · $count checks passed"),
                        folded = hidden.flatMapTo(mutableSetOf()) { turn -> turn.entries.map { it.id } + turn.id },
                    )
                    hidden.forEach { lines.remove(it.id) }
                    run.retainAll { it.id == last.id }
                }
            }
            turns += run
            run.clear()
            checks = null
        }

        for (turn in source) {
            val startsTurn = ended
            ended = turn.summary != null
            val user = (turn.prompt?.kind as? EntryKind.User)?.takeIf { it.guest == null }
            val said = user?.let(digest)
            if (said == null) {
                close()
                turns += turn
                continue
            }
            lines[turn.id] = UpdateLine(said, toMs = turn.summary?.endedMs)
            val isPlain = startsTurn && isPlain(turn)
            if (isPlain) plain += turn.id
            val passing = said.passing
            if (!folds || !isPlain || passing == null) {
                close()
                turns += turn
                continue
            }
            if (checks?.key != passing.key) close()
            checks = passing
            run += turn
        }
        close()
        this.lines = lines
        this.plain = plain
        this.turns = turns
    }

    private companion object {
        /**
         * Whether a turn did nothing its line cannot stand for: it did not fail, change a file, warn, show a
         * picture, or ask the person anything.
         */
        fun isPlain(turn: ChatTurn): Boolean = turn.entries.all { entry ->
            when (val kind = entry.kind) {
                is EntryKind.User, is EntryKind.Thought -> true
                is EntryKind.Agent -> !drawsMore(kind.text)
                is EntryKind.TurnEntry -> kind.end == TurnEnd.DONE && kind.patch == null
                is EntryKind.ToolEntry -> kind.kind !in setOf(ToolKind.EDIT, ToolKind.DELETE, ToolKind.MOVE) &&
                    kind.content.none { it is ToolContent.Diff || it is ToolContent.Image }
                else -> false
            }
        }

        /**
         * Whether [text] draws more than words: a fenced block, which may be a page or a component, a picture,
         * a link alone on its line, which may be a video, a card, buttons, or an effect. `::next` suggestions alone draw nothing in the chat.
         */
        fun drawsMore(text: String): Boolean = listOf("```", "~~~", "![").any { it in text } ||
            text.lineSequence().any {
                val line = it.trim()
                line.startsWith("::") && !line.startsWith("::next ") || line.startsWith("[") && line.endsWith(")")
            }
    }
}
