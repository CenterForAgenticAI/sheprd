package org.sheprd.remote.ui.settings.vault

import org.junit.Assert.assertEquals
import org.junit.Test
import org.sheprd.vault.VaultScope
import java.time.ZoneOffset

class VaultFormattingTests {
    private val names = mapOf("d1" to "Studio", "d2" to "MacBook Air")

    @Test
    fun scopeSummaries() {
        assertEquals("Ask every time", VaultFormatting.scopeSummary(VaultScope(), names))
        assertEquals("Any computer", VaultFormatting.scopeSummary(VaultScope(anyComputer = true, computers = listOf("d1")), names))
        assertEquals("Studio", VaultFormatting.scopeSummary(VaultScope(computers = listOf("d1")), names))
        assertEquals("Studio, MacBook Air", VaultFormatting.scopeSummary(VaultScope(computers = listOf("d1", "d2")), names))
        assertEquals("3 computers", VaultFormatting.scopeSummary(VaultScope(computers = listOf("d1", "d2", "d3")), names))
        assertEquals("1 computer", VaultFormatting.scopeSummary(VaultScope(computers = listOf("gone")), names))
        assertEquals(
            "Any computer · org/app",
            VaultFormatting.scopeSummary(VaultScope(anyComputer = true, repositories = listOf("https://github.com/org/app.git")), names),
        )
        assertEquals("2 repositories", VaultFormatting.scopeSummary(VaultScope(repositories = listOf("a", "b")), names))
    }

    @Test
    fun saveKeepsARepositoryTypedButNotAdded() {
        val scope = VaultScope(repositories = listOf("https://github.com/org/app"))
        assertEquals(
            listOf("https://github.com/org/app", "https://github.com/org/api"),
            VaultFormatting.withPendingRepository(scope, "  https://github.com/org/api ").repositories,
        )
        assertEquals(scope, VaultFormatting.withPendingRepository(scope, "   "))
        assertEquals(scope, VaultFormatting.withPendingRepository(scope, "https://github.com/org/app"))
    }

    @Test
    fun repositoryShortNames() {
        assertEquals("org/app", VaultFormatting.repositoryShortName("git@github.com:org/app.git"))
        assertEquals("org/app", VaultFormatting.repositoryShortName("https://github.com/org/app/"))
    }

    @Test
    fun updatedLabels() {
        assertEquals("Updated just now", VaultFormatting.updated(100, 130))
        assertEquals("Updated 5 min ago", VaultFormatting.updated(0, 300))
        assertEquals("Updated 2 h ago", VaultFormatting.updated(0, 7_200))
        assertEquals("Updated 3 d ago", VaultFormatting.updated(0, 3 * 86_400))
        assertEquals("Updated just now", VaultFormatting.updated(500, 100))
        assertEquals(true, VaultFormatting.updated(0, 30 * 86_400, ZoneOffset.UTC).startsWith("Updated "))
    }
}
