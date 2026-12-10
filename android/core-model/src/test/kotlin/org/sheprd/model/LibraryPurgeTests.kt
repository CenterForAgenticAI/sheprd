package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LibraryPurgeTests {
    private val plan = LibraryPurgePlan(
        listOf("a" to "studio", "b" to "m4max", "c" to "framework").map { (device, name) -> LibraryPurgePlan.Computer(device, name) },
    )

    @Test
    fun `sizes add up as computers answer`() {
        assertEquals("Checking…", plan.sizeLabel)
        val first = plan.answered("a", LibraryPurgeAnswer.Sized(LibraryPurged(2, 1024)))
        assertTrue(first.asking)
        val done = first.answered("b", LibraryPurgeAnswer.Sized(LibraryPurged(1, 1024))).answered("c", LibraryPurgeAnswer.Kept)
        assertFalse(done.asking)
        assertEquals("3 files, 2.0 KiB", done.sizeLabel)
    }

    @Test
    fun `the confirmation names the computers purged and those that keep theirs`() {
        val ready = plan.answered("a", LibraryPurgeAnswer.Sized(LibraryPurged(2, 1024)))
            .answered("b", LibraryPurgeAnswer.Sized(LibraryPurged(1, 0)))
            .answered("c", LibraryPurgeAnswer.Kept)
        val text = ready.confirmation(LibraryPurgeAge.QUARTER)
        assertTrue(text, text.startsWith("Removes 3 files (1.0 KiB) sent more than 90 days ago from studio and m4max."))
        assertTrue(text, text.endsWith("framework can't be reached and keeps its files."))
    }

    @Test
    fun `nothing to purge is said as such`() {
        val empty = plan.computers.fold(plan) { it, computer -> it.answered(computer.device, LibraryPurgeAnswer.Sized(LibraryPurged())) }
        assertEquals("Nothing to purge", empty.sizeLabel)
        assertNull(empty.keepingLabel)
        assertEquals(emptyList<LibraryPurgePlan.Computer>(), empty.purging)
        val gone = plan.computers.fold(plan) { it, computer -> it.answered(computer.device, LibraryPurgeAnswer.Kept) }
        assertEquals("No computer answered", gone.sizeLabel)
        assertEquals("studio, m4max and framework can't be reached and keep their files.", gone.keepingLabel)
        assertEquals("No files were purged. studio, m4max and framework kept their files", gone.outcome)
    }

    @Test
    fun `an age is counted back from now`() {
        assertEquals(10L, LibraryPurgeAge.MONTH.before(30L * 86_400_000 + 10))
    }
}
