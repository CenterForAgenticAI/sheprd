package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Test

class ComposerShortcutTests {
    @Test
    fun labelIsTheTriggerOrTheTextsFirstLine() {
        assertEquals("ship", TextShortcut("a", "  ship ", "Commit and push").label)
        assertEquals("Commit and push", TextShortcut("a", "", "  Commit and push\nthen open a PR").label)
        val long = "x".repeat(41)
        assertEquals("x".repeat(40) + "…", TextShortcut("a", "", long).label)
    }

    @Test
    fun appendingAddsASpaceOnlyWhenNeeded() {
        val shortcut = TextShortcut("a", "", "push")
        assertEquals("push", shortcut.appendedTo(""))
        assertEquals("then push", shortcut.appendedTo("then"))
        assertEquals("then push", shortcut.appendedTo("then "))
        assertEquals("then\npush", shortcut.appendedTo("then\n"))
    }

    @Test
    fun menuOffersUsableShortcutsWithoutTheIssuePrompt() {
        val shortcuts = TextShortcuts(
            listOf(
                TextShortcut("a", "", "alpha"),
                TextShortcut("bad id!", "", "beta"),
                TextShortcut("c", "", "y".repeat(TextShortcut.MAX_TEXT + 1)),
                TextShortcut(TextShortcut.ISSUE_PROMPT_ID, "", "Fix #{number}"),
                TextShortcut("p", "", "pinned", pinned = true),
            ),
            sort = ShortcutSort.MANUAL,
        )
        assertEquals(listOf("p", "a"), shortcuts.usable().map { it.id })
    }
}
