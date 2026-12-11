package org.sheprd.model

/** How old a purge leaves files alone until. */
enum class LibraryPurgeAge(val label: String, val days: Int) {
    MONTH("30 days", 30),
    QUARTER("90 days", 90),
    YEAR("1 year", 365);

    /** The time before which everything goes. */
    fun before(nowMs: Long): Long = nowMs - days * 86_400_000L
}

/** What a purge would remove, or did, on one computer. */
sealed interface LibraryPurgeAnswer {
    data object Asking : LibraryPurgeAnswer
    data class Sized(val purged: LibraryPurged) : LibraryPurgeAnswer

    /** Unreachable, or it refused: its files stay. */
    data object Kept : LibraryPurgeAnswer
}

/**
 * A purge being chosen: what each paired computer would remove. Every
 * computer only removes its own copies, so their sizes add up.
 */
data class LibraryPurgePlan(val computers: List<Computer>) {
    data class Computer(val device: String, val name: String, val answer: LibraryPurgeAnswer = LibraryPurgeAnswer.Asking)

    val asking: Boolean get() = computers.any { it.answer == LibraryPurgeAnswer.Asking }

    /** The computers that have something to remove. */
    val purging: List<Computer> get() = computers.filter { (it.answer as? LibraryPurgeAnswer.Sized)?.purged?.files?.let { files -> files > 0 } == true }

    val keeping: List<Computer> get() = computers.filter { it.answer == LibraryPurgeAnswer.Kept }

    val total: LibraryPurged
        get() = computers.mapNotNull { (it.answer as? LibraryPurgeAnswer.Sized)?.purged }.fold(LibraryPurged(), LibraryPurged::plus)

    fun answered(device: String, answer: LibraryPurgeAnswer): LibraryPurgePlan =
        copy(computers = computers.map { if (it.device == device) it.copy(answer = answer) else it })

    /** The size found so far, such as "214 files, 1.20 GiB". */
    val sizeLabel: String
        get() = when {
            total.files > 0 -> "${filesLabel(total.files)}, ${formatByteSize(total.bytes)}"
            asking -> "Checking…"
            computers.all { it.answer == LibraryPurgeAnswer.Kept } -> "No computer answered"
            else -> "Nothing to purge"
        }

    /** What the confirmation says: what goes, from where, what stays, and who keeps theirs. */
    fun confirmation(age: LibraryPurgeAge): String = listOfNotNull(
        "Removes ${filesLabel(total.files)} (${formatByteSize(total.bytes)}) sent more than ${age.label} ago from ${names(purging)}.",
        "They stay listed with their previews, but can no longer be opened or saved.",
        keepingLabel,
    ).joinToString("\n\n")

    /** Names the computers that did not answer, or null when all did. */
    val keepingLabel: String?
        get() = keeping.takeIf { it.isNotEmpty() }?.let { kept ->
            if (kept.size == 1) "${names(kept)} can't be reached and keeps its files."
            else "${names(kept)} can't be reached and keep their files."
        }

    /** What a purge that ran with these answers did. */
    val outcome: String
        get() = listOfNotNull(
            if (total.files > 0) "Purged ${filesLabel(total.files)}, ${formatByteSize(total.bytes)}" else "No files were purged",
            keeping.takeIf { it.isNotEmpty() }?.let { "${names(it)} kept ${if (it.size == 1) "its" else "their"} files" },
        ).joinToString(". ")

    private fun names(computers: List<Computer>): String {
        val names = computers.map { it.name }
        return if (names.size < 2) names.joinToString() else names.dropLast(1).joinToString() + " and " + names.last()
    }

    private fun filesLabel(files: Long): String = if (files == 1L) "1 file" else "$files files"
}
