package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Test

class ShortcutMenuTests {
    @Test
    fun menuOffersPinnedThenMostUsedAndHidesWhatCannotBeSent() {
        val shortcuts = TextShortcuts(
            listOf(
                TextShortcut("rare", "Rare", "rare", uses = 1),
                TextShortcut("often", "Often", "often", uses = 9),
                TextShortcut("blank", "Blank", " \n"),
                TextShortcut("long", "Long", "x".repeat(TextShortcut.MAX_TEXT + 1)),
                TextShortcut("pin", "Pin", "pin", pinned = true),
            ),
        ).withIssuePrompt("Fix #{number}", 20)
        assertEquals(listOf("pin", "often", "rare"), shortcuts.offered().map { it.id })
    }

    @Test
    fun labelFallsBackToTheFirstLineOfTheText() {
        assertEquals("Ship it", TextShortcut("a", " Ship it ", "commit").label)
        assertEquals("first", TextShortcut("a", "", "\nfirst\nsecond").label)
        assertEquals("😀".repeat(40) + "…", TextShortcut("a", "", "😀".repeat(41)).label)
    }

    @Test
    fun addingKeepsTheDraftAndSeparatesWithOneSpace() {
        val shortcut = TextShortcut("a", "Go", "go on")
        assertEquals("go on", shortcut.addedTo(""))
        assertEquals("yes go on", shortcut.addedTo("yes"))
        assertEquals("yes go on", shortcut.addedTo("yes "))
        assertEquals("yes\ngo on", shortcut.addedTo("yes\n"))
    }
}
