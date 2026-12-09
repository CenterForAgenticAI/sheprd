package org.sheprd.vault

import java.util.UUID

/** What the person typed for one record. A null [value] on an edit keeps the sealed value. */
data class VaultDraft(
    val name: String,
    val label: String = "",
    val note: String = "",
    val scope: VaultScope = VaultScope(),
    val value: SecretValue? = null,
) {
    /** Trims what should never carry stray spaces: the name, label, and repository URLs. */
    fun normalized(): VaultDraft = copy(
        name = name.trim(),
        label = label.trim(),
        scope = scope.copy(
            computers = scope.computers.distinct(),
            repositories = scope.repositories.map(String::trim).filter(String::isNotEmpty).distinct(),
        ),
    )
}

/** Pure vault edits. Each returns the new file and leaves the old one untouched. */
object VaultEdits {
    /** Whether saving [draft] needs the vault key: a new value, or a rename that must re-seal. */
    fun needsKey(file: VaultFile, draft: VaultDraft, editingId: String?): Boolean {
        if (draft.value != null || editingId == null) return true
        return file.entry(editingId)?.name != draft.name
    }

    fun add(
        file: VaultFile,
        draft: VaultDraft,
        key: VaultKey,
        now: Long,
        id: String = UUID.randomUUID().toString(),
    ): VaultFile {
        check(draft, file, editingId = null)
        val value = draft.value ?: throw VaultInvalidException(setOf(VaultProblem.VALUE_BLANK))
        val entry = VaultEntry(
            id = id,
            name = draft.name,
            label = draft.label,
            note = draft.note,
            scope = draft.scope,
            defaultDestination = draft.scope.defaultDestination,
            created = now,
            updated = now,
            sealed = VaultSeal.seal(key, id, draft.name, value),
        )
        return file.copy(entries = file.entries + entry)
    }

    /**
     * Applies [draft] to record [id]. A new value is sealed; a rename re-seals the old
     * value under the new name, so [key] is needed for both, and may be null otherwise.
     */
    fun update(file: VaultFile, id: String, draft: VaultDraft, key: VaultKey?, now: Long): VaultFile {
        val old = file.entry(id) ?: throw NoSuchElementException("No vault record $id")
        check(draft, file, editingId = id)
        val sealed = when {
            draft.value != null -> VaultSeal.seal(requireKey(key), id, draft.name, draft.value)
            draft.name != old.name -> {
                val opened = VaultSeal.open(requireKey(key), id, old.name, old.sealed)
                VaultSeal.seal(requireKey(key), id, draft.name, opened)
            }
            else -> old.sealed
        }
        val destination = if (old.defaultDestination == old.scope.defaultDestination) {
            draft.scope.defaultDestination
        } else {
            old.defaultDestination
        }
        val updated = old.copy(
            name = draft.name,
            label = draft.label,
            note = draft.note,
            scope = draft.scope,
            defaultDestination = destination,
            updated = now,
            sealed = sealed,
        )
        return file.copy(entries = file.entries.map { if (it.id == id) updated else it })
    }

    fun delete(file: VaultFile, id: String): VaultFile =
        file.copy(entries = file.entries.filterNot { it.id == id })

    fun open(file: VaultFile, id: String, key: VaultKey): SecretValue {
        val entry = file.entry(id) ?: throw NoSuchElementException("No vault record $id")
        return VaultSeal.open(key, entry.id, entry.name, entry.sealed)
    }

    private fun check(draft: VaultDraft, file: VaultFile, editingId: String?) {
        val problems = VaultRules.problems(draft, file, editingId)
        if (problems.isNotEmpty()) throw VaultInvalidException(problems)
    }

    private fun requireKey(key: VaultKey?): VaultKey =
        key ?: throw IllegalStateException("This edit re-seals the value and needs the vault key")
}
