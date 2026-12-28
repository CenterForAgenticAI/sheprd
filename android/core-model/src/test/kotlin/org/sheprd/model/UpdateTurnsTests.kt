package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class UpdateTurnsTests {
    /** Stands in for the Rust reader: `#7 passed`, `#7 failed`, or the person's words. */
    private fun digest(user: EntryKind.User): UpdateDigest? {
        val parts = user.text.split(" ")
        if (parts.size != 2 || !parts[0].startsWith("#")) return null
        val subject = parts[0]
        return if (parts[1] == "passed") {
            UpdateDigest("pull_requests", "passed", "$subject · A check passed", UpdateDigest.Passing(subject, 1))
        } else {
            UpdateDigest("pull_requests", "failed", "$subject · A check failed")
        }
    }

    private fun turn(id: Long, prompt: String, reply: String = "Noted.", end: TurnEnd = TurnEnd.DONE, tool: EntryKind.ToolEntry? = null) =
        listOfNotNull(
            Entry(id, EntryKind.User(prompt)),
            tool?.let { Entry(id + 1, it) },
            Entry(id + 2, EntryKind.Agent(reply)),
            Entry(id + 3, EntryKind.TurnEntry(1000, end, endedMs = id * 60_000)),
        )

    private fun fold(entries: List<Entry>, opened: Set<Long> = emptySet()) =
        UpdateTurns(ChatTurns.split(entries), opened, digest = ::digest)

    @Test
    fun `passing checks fold into the last of their run`() {
        val entries = turn(10, "Fix it") + turn(20, "#7 passed") + turn(30, "#7 passed") + turn(40, "#7 passed")
        val updates = fold(entries)
        assertEquals(listOf(10L, 40L), updates.turns.map { it.id })
        val line = updates.lines.getValue(40)
        assertEquals("#7 · 3 checks passed", line.digest.text)
        assertEquals(2, line.earlier)
        assertEquals(1_200_000L, line.fromMs)
        assertEquals(2_400_000L, line.toMs)
        assertTrue(22L in line.folded)

        // Opened, each has its own line again; it stays open as it grows.
        val opened = fold(entries + turn(50, "#7 passed"), setOf(40))
        assertEquals(listOf(10L, 20L, 30L, 40L, 50L), opened.turns.map { it.id })
        assertTrue(opened.lines.getValue(50).isOpen)
        assertEquals("#7 · A check passed", opened.lines.getValue(50).digest.text)
    }

    @Test
    fun `hiding one run leaves another open`() {
        val entries = turn(10, "#7 passed") + turn(20, "#7 passed") + turn(30, "Fix it") +
            turn(40, "#7 passed") + turn(50, "#7 passed")
        val both = setOf(20L, 50L)
        val run = fold(entries, both).lines.getValue(20).run
        assertEquals(setOf(10L, 20L), run)
        val left = fold(entries, both - run)
        assertEquals(listOf(20L, 30L, 40L, 50L), left.turns.map { it.id })
        assertTrue(left.lines.getValue(50).isOpen)
    }

    @Test
    fun `only turns with nothing to see fold`() {
        val edit = EntryKind.ToolEntry("e", kind = ToolKind.EDIT, title = "Edit")
        val shot = edit.copy(kind = ToolKind.READ, content = listOf(ToolContent.Image(ChatImage("", "image/png"))))
        for (entries in listOf(
            turn(20, "#7 passed", tool = edit.copy(kind = ToolKind.DELETE)) + turn(30, "#7 passed"),
            turn(20, "#7 passed", tool = edit.copy(kind = ToolKind.MOVE)) + turn(30, "#7 passed"),
            turn(20, "#7 passed", tool = shot) + turn(30, "#7 passed"),
            turn(20, "#7 failed") + turn(30, "#7 passed"),
            turn(20, "#8 passed") + turn(30, "#7 passed"),
            turn(20, "#7 passed", end = TurnEnd.FAILED) + turn(30, "#7 passed"),
            turn(20, "#7 passed", tool = edit) + turn(30, "#7 passed"),
            turn(20, "#7 passed", "Pick:\n```html\n<b>A</b>\n```") + turn(30, "#7 passed"),
            turn(20, "#7 passed", "Pick:\n~~~sheprd-luau\nreturn 1\n~~~") + turn(30, "#7 passed"),
            turn(20, "#7 passed", "Look: ![the page](/tmp/a.png)") + turn(30, "#7 passed"),
            turn(20, "#7 passed", "Watch:\n\n[the page](/tmp/a.mp4)") + turn(30, "#7 passed"),
            turn(20, "#7 passed", "Ready.\n::button[Open](https://example.com)") + turn(30, "#7 passed"),
        )) {
            assertEquals(listOf(20L, 30L), fold(entries).turns.map { it.id })
        }
        assertEquals(1, fold(turn(20, "#7 passed", "Ok.\n::next Merge it") + turn(30, "#7 passed")).turns.size)
    }

    @Test
    fun `pull requests of two repositories with one number stay apart`() {
        val updates = UpdateTurns(ChatTurns.split(turn(20, "acme/app") + turn(30, "other/lib"))) { user ->
            UpdateDigest("pull_requests", "passed", "#7 · A check passed", UpdateDigest.Passing("#7", 1, "${user.text}#7"))
        }
        assertEquals(2, updates.turns.size)
    }

    @Test
    fun `an update that joins the person's turn keeps its footer`() {
        val steered = turn(10, "Fix it").dropLast(1) + turn(20, "#7 passed") + turn(30, "#7 passed")
        val updates = fold(steered)
        assertEquals(listOf(10L, 20L, 30L), updates.turns.map { it.id })
        assertEquals(setOf(30L), updates.plain)
    }

    @Test
    fun `a guest's words are never an update`() {
        val guest = Entry(1, EntryKind.User("#7 passed", guest = Guest("Bob", "tma")))
        assertTrue(fold(listOf(guest)).lines.isEmpty())
    }

    @Test
    fun `a row's update reads from the computer's wire form`() {
        val json = """{"kind":"pull_requests","mark":"passed","text":"#7 · A check passed","passing":{"subject":"#7","count":1}}"""
        val digest = SheprdJson.decodeFromString<UpdateDigest>(json)
        assertEquals(UpdateDigest.Passing("#7", 1), digest.passing)
        val newer = SheprdJson.decodeFromString<UpdateDigest>("""{"kind":"moon","mark":"full","text":"Hi"}""")
        assertTrue(!newer.passed && !newer.failed)
        assertNull(newer.passing)
    }
}
