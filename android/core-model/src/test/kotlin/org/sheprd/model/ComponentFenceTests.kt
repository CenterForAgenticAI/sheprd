package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ComponentFenceTests {
    private fun fence(text: String): MarkdownBlock.Code =
        AgentMessage.parse(text).parts.filterIsInstance<AgentMessage.Part.Markdown>()
            .flatMap { it.blocks }.filterIsInstance<MarkdownBlock.Code>().single()

    @Test
    fun onlyAClosedComponentFenceRuns() {
        assertTrue(ComponentFence.runs(fence("Here:\n```sheprd-luau\nreturn 1\n```\nDone")))
        assertTrue(ComponentFence.runs(fence("~~~~sheprd-luau\nlocal s = [[\n~~~\n]]\n~~~~")))
        assertFalse(ComponentFence.runs(fence("```luau\nreturn 1\n```")))
        assertFalse(ComponentFence.runs(fence("```\nreturn 1\n```")))
    }

    @Test
    fun aStreamingFenceStaysCodeUntilItCloses() {
        val message = "```sheprd-luau\nlocal a = 1\nreturn a\n```"
        for (end in "```sheprd-luau\n".length until message.length) {
            assertFalse("after $end characters", ComponentFence.runs(fence(message.take(end))))
        }
        assertTrue(ComponentFence.runs(fence(message)))
    }

    @Test
    fun aLongSourceStaysCode() {
        val longest = MarkdownBlock.Code(ComponentFence.LANGUAGE, "é".repeat(ComponentFence.MAX_SOURCE / 2))
        assertTrue(ComponentFence.runs(longest))
        assertFalse(ComponentFence.runs(longest.copy(text = longest.text + "x")))
        assertEquals(32 * 1024, ComponentFence.MAX_SOURCE)
    }
}
