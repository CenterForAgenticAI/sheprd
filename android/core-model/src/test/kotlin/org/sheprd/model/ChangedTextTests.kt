package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Test

class ChangedTextTests {
    private fun lines(old: String?, new: String) = ChangedText("a.kt", old, new).changedLines.map { "${it.mark}${it.text}" }

    @Test
    fun `only the lines one side has are shown, removed ones first`() {
        assertEquals(listOf("-two", "+2", "+four"), lines("one\ntwo\nthree", "one\n2\nthree\nfour"))
    }

    @Test
    fun `a new file is all added lines`() {
        assertEquals(listOf("+one", "+two"), lines(null, "one\ntwo"))
    }
}
