package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.EdgeIndex.Mark
import org.sheprd.model.Home.AgentStatus

/** The same cases as iOS's `EdgeIndexTests`, then Android's fitting and hit testing. */
class EdgeIndexTests {
    private val metrics = EdgeIndex.Metrics(letter = 16f, dot = 9f)

    private fun part(title: String, count: Int, status: AgentStatus = AgentStatus.IDLE) =
        EdgeIndex.Part("s/$title", title, List(count) { EdgeIndex.Row("$title/$it", status) })

    @Test
    fun `a letter then a dot per row`() {
        val entries = EdgeIndex.entries(listOf(part("Done", 2, AgentStatus.DONE), part("idle", 1)), capacity = 50)
        assertEquals(
            listOf(Mark.Letter("D"), Mark.Dot(AgentStatus.DONE), Mark.Dot(AgentStatus.DONE), Mark.Letter("I"), Mark.Dot(AgentStatus.IDLE)),
            entries.map { it.mark },
        )
        assertEquals(listOf("s/Done", "Done/0", "Done/1", "s/idle", "idle/0"), entries.map { it.target })
    }

    @Test
    fun `a folded section keeps its letter`() {
        val entries = EdgeIndex.entries(listOf(part("Done", 0), part("Working", 2)), capacity = 50)
        assertEquals(listOf("s/Done", "s/Working", "Working/0", "Working/1"), entries.map { it.target })
        assertEquals(listOf("s/Done", "s/Working", "Working/0"), EdgeIndex.entries(listOf(part("Done", 0), part("Working", 2)), 1).map { it.target })
    }

    @Test
    fun `many rows are thinned to fit`() {
        val parts = listOf(part("Done", 20, AgentStatus.DONE), part("Working", 2, AgentStatus.WORKING), part("Idle", 122))
        val entries = EdgeIndex.entries(parts, capacity = 40)
        fun dots(status: AgentStatus) = entries.count { it.mark == Mark.Dot(status) }
        assertTrue(entries.size <= 40)
        assertEquals(3, entries.count { it.mark is Mark.Letter })
        assertTrue(dots(AgentStatus.WORKING) >= 1 && dots(AgentStatus.IDLE) > dots(AgentStatus.DONE))
        assertTrue(entries.any { it.target == "Idle/0" })
    }

    @Test
    fun `one long section beside short ones keeps its dots`() {
        val parts = listOf(part("Idle", 100), part("Done", 1), part("Working", 1), part("Starred", 1))
        val entries = EdgeIndex.fitting(parts, 514f, metrics)
        assertTrue(metrics.total(entries) <= 514f)
        assertEquals(4, entries.count { it.mark is Mark.Letter })
        assertEquals(50, entries.count { it.mark is Mark.Dot })
        assertTrue(entries.map { it.target }.containsAll(listOf("Done/0", "Working/0", "Starred/0")))
    }

    @Test
    fun `entries stay within capacity whenever each open section has a dot`() {
        for (sizes in listOf(listOf(100, 1, 1, 1), listOf(3, 3, 3), listOf(0, 40, 7, 2), listOf(1, 1, 1, 60, 5))) {
            val parts = sizes.mapIndexed { i, size -> part("s$i", size) }
            val fewest = sizes.size + sizes.count { it > 0 }
            for (capacity in fewest..sizes.size + sizes.sum()) {
                val targets = EdgeIndex.entries(parts, capacity).map { it.target }
                assertTrue("$sizes in $capacity", targets.size <= capacity)
                assertEquals(targets.size, targets.toSet().size)
                assertTrue(sizes.indices.all { sizes[it] == 0 || "s$it/0" in targets })
            }
        }
    }

    @Test
    fun `what fits never runs past the height`() {
        val long = listOf(part("Done", 20), part("Idle", 122))
        val byWorkspace = List(40) { part("w$it", 1) }
        for (parts in listOf(long, byWorkspace)) {
            for (height in listOf(0f, 10f, 100f, 300f, 600f)) {
                assertTrue(metrics.total(EdgeIndex.fitting(parts, height, metrics)) <= height)
            }
        }
        val letters = EdgeIndex.fitting(byWorkspace, 320f, metrics)
        assertEquals(20, letters.size)
        assertTrue(letters.all { it.mark is Mark.Letter })
    }

    @Test
    fun `a touch lands on the mark under it, or the nearest end`() {
        val entries = EdgeIndex.entries(listOf(part("Done", 2)), capacity = 50)
        fun at(y: Float) = EdgeIndex.at(entries, y, metrics)?.target
        assertEquals("s/Done", at(-20f))
        assertEquals("s/Done", at(15f))
        assertEquals("Done/0", at(16f))
        assertEquals("Done/1", at(25f))
        assertEquals("Done/1", at(500f))
        assertNull(EdgeIndex.at(emptyList(), 5f, metrics))
    }
}
