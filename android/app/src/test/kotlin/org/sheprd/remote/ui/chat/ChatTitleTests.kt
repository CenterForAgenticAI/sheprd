package org.sheprd.remote.ui.chat

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

/** A chat named after its latest prompt is told apart from one with its own name. */
class ChatTitleTests {
    private val prompt = "The top iOS now shows similar text,\nis this because we rename tabs automatically now?"

    @Test
    fun `a title cut from the prompt repeats it`() {
        assertTrue(ChatTitle.repeats("The top iOS now shows similar text, is…", prompt))
        assertTrue(ChatTitle.repeats("The top iOS now shows simi…", prompt))
    }

    @Test
    fun `a whole short prompt repeats it`() {
        assertTrue(ChatTitle.repeats("Fix the build", "  Fix the\tbuild "))
    }

    @Test
    fun `a title of its own does not repeat it`() {
        assertFalse(ChatTitle.repeats("iOS title ribbon", prompt))
        assertFalse(ChatTitle.repeats("", prompt))
        assertFalse(ChatTitle.repeats("…", prompt))
    }
}
