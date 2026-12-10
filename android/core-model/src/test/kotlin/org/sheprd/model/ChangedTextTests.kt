package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Test

class ChangedTextTests {
    private fun lines(old: String?, new: String) = ChangedText("a.kt", old, new).changedLines.map { "${it.mark}${it.text}" }

    @Test
    fun `changed lines are shown in the file's order`() {
        assertEquals(listOf("-two", "+2", "+four"), lines("one\ntwo\nthree", "one\n2\nthree\nfour"))
    }

    @Test
    fun `a new file is all added lines`() {
        assertEquals(listOf("+one", "+two"), lines(null, "one\ntwo"))
    }

    @Test
    fun `dropping one of two equal lines, and reordering, both show`() {
        assertEquals(listOf("-foo"), lines("foo\nfoo", "foo"))
        assertEquals(listOf("-a", "+a"), lines("a\nb", "b\na"))
        assertEquals(emptyList<String>(), lines("a\nb", "a\nb"))
    }

    @Test
    fun `a change too large to compare still shows every line`() {
        val old = (1..600).joinToString("\n") { "old $it" }
        val new = (1..600).joinToString("\n") { "new $it" }
        assertEquals(1200, lines(old, new).size)
    }
}
