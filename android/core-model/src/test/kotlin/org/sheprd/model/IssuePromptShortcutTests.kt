package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class IssuePromptShortcutTests {
    private val shortcuts = TextShortcuts(
        listOf(TextShortcut("a", ";a", "alpha"), TextShortcut("b", ";b", "beta")),
        updatedMs = 10,
        sort = ShortcutSort.MANUAL,
    )

    @Test
    fun defaultAppliesUntilATemplateIsSaved() {
        assertEquals(TextShortcut.DEFAULT_ISSUE_PROMPT, shortcuts.issuePromptTemplate)
        assertFalse(shortcuts.hasCustomIssuePrompt)
        assertSame(shortcuts, shortcuts.withIssuePrompt(TextShortcut.DEFAULT_ISSUE_PROMPT, 20))
        assertSame(shortcuts, shortcuts.withIssuePrompt("  ", 20))
    }

    @Test
    fun savedTemplateSyncsAsAHiddenShortcut() {
        val saved = shortcuts.withIssuePrompt("Fix #{number}", 20)
        assertEquals("Fix #{number}", saved.issuePromptTemplate)
        assertTrue(saved.hasCustomIssuePrompt)
        assertEquals(20, saved.updatedMs)
        assertEquals(TextShortcut.ISSUE_PROMPT_ID, saved.shortcuts.last().id)
        assertEquals(listOf("a", "b"), saved.visible().map { it.id })
        assertSame(saved, saved.withIssuePrompt("Fix #{number}", 30))
    }

    @Test
    fun resetRemovesTheSavedTemplate() {
        val reset = shortcuts.withIssuePrompt("Fix #{number}", 20).withIssuePrompt(null, 30)
        assertEquals(shortcuts.shortcuts, reset.shortcuts)
        assertEquals(30, reset.updatedMs)
    }

    @Test
    fun editsToOtherShortcutsKeepTheTemplate() {
        val saved = shortcuts.withIssuePrompt("Issue worktree prompt", 20)
        val moved = saved.moving("b", up = true, nowMs = 30)
        assertEquals(listOf("b", "a"), moved.visible().map { it.id })
        assertEquals("Issue worktree prompt", moved.issuePromptTemplate)
        assertSame(moved, moved.moving("a", up = false, nowMs = 40))
        assertEquals("Issue worktree prompt", moved.withSort(ShortcutSort.MOST_USED, 40).issuePromptTemplate)
        assertEquals("Issue worktree prompt", moved.togglingPin("a", 40).issuePromptTemplate)
    }

    @Test
    fun templateIsNeverExpandedOrCounted() {
        val saved = shortcuts.withIssuePrompt("Fix #{number}", 20)
        val draft = "please ${TextShortcut.ISSUE_PROMPT_TITLE}"
        assertEquals(draft to null, saved.expandWithMatch(draft))
        assertSame(saved, saved.recordingUse(TextShortcut.ISSUE_PROMPT_ID, 30))
    }
}
