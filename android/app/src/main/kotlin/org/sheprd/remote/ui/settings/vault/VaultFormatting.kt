package org.sheprd.remote.ui.settings.vault

import org.sheprd.vault.VaultLimits
import org.sheprd.vault.VaultProblem
import org.sheprd.vault.VaultScope
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

/** Pure wording for the Vault pages (no android.*, so it is unit tested in plain JUnit). */
internal object VaultFormatting {
    private val dateFormat = DateTimeFormatter.ofPattern("MMM d, yyyy", Locale.getDefault())

    /**
     * [scope] with the repository URL still typed in its field, so Save keeps
     * what the person entered even when they did not press Add first.
     */
    fun withPendingRepository(scope: VaultScope, input: String): VaultScope {
        val url = input.trim()
        if (url.isEmpty() || url in scope.repositories) return scope
        return scope.copy(repositories = scope.repositories + url)
    }

    /** "Any computer", "Ask every time", or the computers and repositories it is limited to. */
    fun scopeSummary(scope: VaultScope, computerNames: Map<String, String>): String {
        val repos = when (val count = scope.repositories.size) {
            0 -> null
            1 -> repositoryShortName(scope.repositories.first())
            else -> "$count repositories"
        }
        val where = when {
            scope.anyComputer -> "Any computer"
            scope.computers.isEmpty() -> if (repos == null) "Ask every time" else null
            scope.computers.size == 1 -> computerNames[scope.computers.first()] ?: "1 computer"
            scope.computers.size == 2 && scope.computers.all { it in computerNames } ->
                scope.computers.joinToString(", ") { computerNames.getValue(it) }
            else -> "${scope.computers.size} computers"
        }
        return listOfNotNull(where, repos).joinToString(" · ")
    }

    /** `org/app` for `https://github.com/org/app.git` or `git@github.com:org/app`. */
    fun repositoryShortName(url: String): String =
        url.trim().removeSuffix("/").removeSuffix(".git")
            .split('/', ':')
            .filter(String::isNotEmpty)
            .takeLast(2)
            .joinToString("/")
            .ifEmpty { url }

    fun updated(updatedSeconds: Long, nowSeconds: Long, zone: ZoneId = ZoneId.systemDefault()): String {
        val age = (nowSeconds - updatedSeconds).coerceAtLeast(0)
        return when {
            age < 60 -> "Updated just now"
            age < 3_600 -> "Updated ${age / 60} min ago"
            age < 86_400 -> "Updated ${age / 3_600} h ago"
            age < 7 * 86_400 -> "Updated ${age / 86_400} d ago"
            else -> "Updated " + dateFormat.format(Instant.ofEpochSecond(updatedSeconds).atZone(zone))
        }
    }

    fun problem(problem: VaultProblem): String = when (problem) {
        VaultProblem.NAME_INVALID -> "Use letters, digits, and underscores, not starting with a digit."
        VaultProblem.NAME_TOO_LONG -> "Use at most ${VaultLimits.MAX_NAME_BYTES} characters."
        VaultProblem.NAME_TAKEN -> "Another secret already has this name."
        VaultProblem.VALUE_BLANK -> "Enter a value."
        VaultProblem.VALUE_TOO_LARGE -> "Values are limited to 64 KiB."
        VaultProblem.LABEL_TOO_LONG -> "Use at most ${VaultLimits.MAX_LABEL_CHARS} characters."
        VaultProblem.NOTE_TOO_LARGE -> "Notes are limited to 4 KiB."
        VaultProblem.TOO_MANY_ENTRIES -> "The vault holds at most ${VaultLimits.MAX_ENTRIES} secrets."
    }
}
