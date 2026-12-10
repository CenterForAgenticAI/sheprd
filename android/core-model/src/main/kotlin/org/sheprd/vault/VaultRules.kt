package org.sheprd.vault

/** Vault v1 limits, shared with iOS and `sheprd_credentials`. */
object VaultLimits {
    const val KEY_BYTES = 32
    const val NONCE_BYTES = 12
    const val TAG_BYTES = 16
    const val MAX_NAME_BYTES = 128
    const val MAX_VALUE_BYTES = 65_536
    const val MAX_ENTRIES = 1_000
    const val MAX_LABEL_CHARS = 200
    const val MAX_NOTE_BYTES = 4_096
}

/** Why a record cannot be saved. The app words each one. */
enum class VaultProblem {
    NAME_INVALID,
    NAME_TOO_LONG,
    NAME_TAKEN,
    VALUE_BLANK,
    VALUE_TOO_LARGE,
    LABEL_TOO_LONG,
    NOTE_TOO_LARGE,
    TOO_MANY_ENTRIES,
}

class VaultInvalidException(val problems: Set<VaultProblem>) :
    Exception("Vault record rejected: ${problems.joinToString()}")

object VaultRules {
    private val namePattern = Regex("[A-Za-z_][A-Za-z0-9_]*")

    /** The environment-key rule `validate_key` enforces: `[A-Za-z_][A-Za-z0-9_]*`, 1 to 128 bytes. */
    fun isValidName(name: String): Boolean = nameProblem(name) == null

    fun nameProblem(name: String): VaultProblem? = when {
        !namePattern.matches(name) -> VaultProblem.NAME_INVALID
        name.encodeToByteArray().size > VaultLimits.MAX_NAME_BYTES -> VaultProblem.NAME_TOO_LONG
        else -> null
    }

    fun valueProblem(value: SecretValue): VaultProblem? = when {
        value.text.isBlank() -> VaultProblem.VALUE_BLANK
        value.utf8Size > VaultLimits.MAX_VALUE_BYTES -> VaultProblem.VALUE_TOO_LARGE
        else -> null
    }

    fun labelProblem(label: String): VaultProblem? =
        if (label.codePointCount(0, label.length) > VaultLimits.MAX_LABEL_CHARS) VaultProblem.LABEL_TOO_LONG else null

    fun noteProblem(note: String): VaultProblem? =
        if (note.encodeToByteArray().size > VaultLimits.MAX_NOTE_BYTES) VaultProblem.NOTE_TOO_LARGE else null

    /**
     * Everything wrong with saving [draft] into [file], as an add when [editingId]
     * is null or as an edit of that record. A null draft value keeps the sealed one.
     */
    fun problems(draft: VaultDraft, file: VaultFile, editingId: String?): Set<VaultProblem> = buildSet {
        nameProblem(draft.name)?.let(::add)
        if (file.entries.any { it.name == draft.name && it.id != editingId }) add(VaultProblem.NAME_TAKEN)
        val value = draft.value
        if (value != null) {
            valueProblem(value)?.let(::add)
        } else if (editingId == null) {
            add(VaultProblem.VALUE_BLANK)
        }
        labelProblem(draft.label)?.let(::add)
        noteProblem(draft.note)?.let(::add)
        if (editingId == null && file.entries.size >= VaultLimits.MAX_ENTRIES) add(VaultProblem.TOO_MANY_ENTRIES)
    }
}
