package org.sheprd.remote

import org.junit.Assert.assertEquals
import org.junit.Test
import org.sheprd.model.MarkdownBlock

// Run on API 29–34 to catch calls to List.removeFirst/removeLast that pass on JDK 21.
class ChatMarkdownTest {
    @Test
    fun outerPipesKeepEmptyCellsAndEscapedPipes() {
        val table = MarkdownBlock.parse("| A | B | C |\n| --- | --- | --- |\n| | a\\|b | |").single()
        assertEquals(
            MarkdownBlock.Table(listOf("A", "B", "C"), listOf(listOf("", "a|b", ""))),
            table,
        )
    }

    @Test
    fun continuationPreservesCheckmarkAndDepth() {
        val list = MarkdownBlock.parse("- Parent\n  - [x] Child\n    continued\n- Next").single()
        assertEquals(
            MarkdownBlock.BulletList(
                ordered = false,
                start = 1,
                items = listOf(
                    MarkdownBlock.Item("Parent"),
                    MarkdownBlock.Item("Child\ncontinued", depth = 1, checked = true),
                    MarkdownBlock.Item("Next"),
                ),
            ),
            list,
        )
    }
}
