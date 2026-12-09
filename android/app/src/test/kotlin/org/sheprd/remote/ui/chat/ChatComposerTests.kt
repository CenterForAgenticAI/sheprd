package org.sheprd.remote.ui.chat

import org.junit.Assert.assertEquals
import org.junit.Test

class ChatComposerTests {
    @Test
    fun `stop shows only while the agent answers and nothing is drafted`() {
        assertEquals(ComposerAction.Stop, composerAction(answering = true, empty = true))
        assertEquals(ComposerAction.Send, composerAction(answering = false, empty = true))
        assertEquals(ComposerAction.Send, composerAction(answering = false, empty = false))
    }

    @Test
    fun `a draft or picture waiting keeps send available while the agent answers`() {
        assertEquals(ComposerAction.Send, composerAction(answering = true, empty = false))
    }
}
