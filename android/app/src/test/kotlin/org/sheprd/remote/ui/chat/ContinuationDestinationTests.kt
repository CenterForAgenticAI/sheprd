package org.sheprd.remote.ui.chat

import androidx.compose.runtime.saveable.SaverScope
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.ContinueReply
import org.sheprd.model.ContinueRequest
import org.sheprd.model.Entry
import org.sheprd.model.EntryKind
import org.sheprd.model.MarkdownBlock
import org.sheprd.model.PaneKey
import org.sheprd.model.ParentJump
import org.sheprd.model.ResponsePoint
import org.sheprd.model.SessionInfo
import org.sheprd.model.SheprdJson
import org.sheprd.model.TurnEnd
import org.sheprd.model.UpdateDigest
import org.sheprd.model.UpdateLine
import org.sheprd.model.WorkspaceKey

class ContinuationDestinationTests {
    private val workspace = WorkspaceKey("host", "workspace")

    @Test
    fun `parent links use saved ids even when another displayed prompt has the same number`() {
        val pane = PaneKey("host", "parent")
        val jump = ParentJump(pane, 1)
        val session = SheprdJson.decodeFromString<SessionInfo>(
            """{"id":"s","restored_entries":{"1":7,"2":9}}""",
        )
        val rows = flattenChatTurns(
            listOf(
                Entry(1, EntryKind.User("different prompt")),
                Entry(7, EntryKind.User("restored prompt")),
                Entry(9, EntryKind.TurnEntry(100, TurnEnd.DONE, endedMs = 200)),
            ),
            promptsOnly = false,
        )
        assertNull(jump.target(pane, null, rows))
        assertNull(jump.target(PaneKey("other", pane.pane), session, rows))
        assertNull(jump.target(pane, session, rows.take(1)))
        assertEquals(ParentTarget.Row(1), jump.target(pane, session, rows))
        assertEquals(ParentTarget.Row(2), ParentJump(pane, 2).target(pane, session, rows))
        val old = SheprdJson.decodeFromString<SessionInfo>("""{"id":"old"}""")
        assertEquals(ParentTarget.Row(0), jump.target(pane, old, rows))
        assertEquals(ParentTarget.Row(1), ParentJump(pane, 7).target(pane, session, rows))
    }

    @Test
    fun `restored response expands its update then finds the last block without a footer`() {
        val pane = PaneKey("host", "parent")
        val jump = ParentJump(pane, 2)
        val session = SessionInfo(id = "s", restoredEntries = mapOf(2L to 9L))
        val folded = ChatListItem.Update(12, "checks", UpdateLine(UpdateDigest(), folded = setOf(9L)))
        assertEquals(ParentTarget.Expand(12), jump.target(pane, session, listOf(folded)))
        val point = ResponsePoint(9, 200)
        val rows = listOf(
            ChatListItem.MarkdownRow("a", MarkdownBlock.Paragraph("first"), 8, point),
            ChatListItem.MarkdownRow("b", MarkdownBlock.Paragraph("last"), 8, point),
        )
        assertEquals(ParentTarget.Row(1), jump.target(pane, session, rows))
    }

    @Test
    fun `one footer retains the review patch and fork boundary for the same turn`() {
        val summary = EntryKind.TurnEntry(100, TurnEnd.DONE, endedMs = 200, patch = "diff")
        val entries = listOf(Entry(1, EntryKind.User("change it")), Entry(5, summary))
        val rows = flattenChatTurns(entries, promptsOnly = false)
        val footer = rows.filterIsInstance<ChatListItem.TurnFooter>().single()
        assertEquals(5L, footer.turnId)
        assertEquals("diff", footer.summary.patch)
        assertEquals(ResponsePoint(5, 200), footer.point)
    }

    @Test
    fun `chat forks and both history entry points recover the original ticket after recreation`() {
        val response = ContinueRequest("response", pane = "pane", session = "source", through = 4, ended = 20)
        for (destination in listOf(
            ContinuationDestination(workspace, "pane", response),
            ContinuationDestination(workspace, "pane", ContinueRequest("edit_prompt", pane = "pane", session = "source", through = 1)),
            ContinuationDestination(workspace, "pane", ContinueRequest("prompt", pane = "pane", session = "source", through = 2)),
            ContinuationDestination(workspace, "pane"),
            ContinuationDestination(workspace),
        )) {
            for (resume in listOf(false, true)) {
                val opening = destination.copy(pending = PendingContinuation("ticket", resume, "Continue work"))
                val saved = with(continuationSaver) { SaverScope { true }.save(opening) }!!
                val restored = continuationSaver.restore(saved)!!
                assertEquals(opening, restored)
                assertEquals(ContinueRequest("status", ticket = "ticket"), restored.pending?.status())
            }
        }
    }

    @Test
    fun `opening a prompt requests the unsent draft on this device`() {
        val open = ContinueRequest("open", ticket = "ticket", mode = "context", agent = "codex", localDraft = true)
        assertTrue(SheprdJson.encodeToString(ContinueRequest.serializer(), open).contains("\"local_draft\":true"))
        val result = SheprdJson.decodeFromString<ContinueReply>("""{"state":"done","pane":"child","draft":"revise me"}""")
        assertEquals("revise me", result.draft)
    }

    @Test
    fun `a shortened reply is distinct from an omitted transcript prefix`() {
        val old = SheprdJson.decodeFromString<ContinueReply>("""{"omitted":1}""")
        assertFalse(old.latestTruncated)
        val shortened = SheprdJson.decodeFromString<ContinueReply>("""{"latest_truncated":true}""")
        assertTrue(shortened.latestTruncated)
        assertEquals(0, shortened.omitted)
    }
}
