package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Test

class ContinuationTests {
    @Test fun worktreeChoicesRequireAnUpdatedHost() {
        assertEquals(false, SheprdJson.decodeFromString<ContinueReply>("{}").worktrees)
        assertEquals(true, SheprdJson.decodeFromString<ContinueReply>("""{"worktrees":true}""").worktrees)
    }

    @Test fun olderHostsAndSearchHitsDecode() {
        assertEquals(false, SheprdJson.decodeFromString<ContinueReply>("{}").searched)
        val found = SheprdJson.decodeFromString<ContinueReply>(
            """{"searched":true,"sessions":[{"id":"id","agent":"antigravity","title":"A fix","folder":"app","messages":2,"missing":false,"snippet":"A reply"}]}""",
        )
        assertEquals(true, found.searched)
        assertEquals("A reply", found.sessions.single().snippet)
    }

    @Test fun recentlyClosedRequiresAnUpdatedHostAndKeepsCloseTime() {
        assertEquals(false, SheprdJson.decodeFromString<ContinueReply>("{}").closed)
        val reply = SheprdJson.decodeFromString<ContinueReply>(
            """{"closed":true,"sessions":[{"id":"id","agent":"claude","title":"Fix","folder":"app","messages":2,"missing":false,"updated":100,"closed_ms":250}]}""",
        )
        assertEquals(true, reply.closed)
        assertEquals(250L, reply.sessions.single().closedMs)
        assertEquals(100L, reply.sessions.single().updated)
    }

    @Test fun onlyCompletedResponsesHaveActions() {
        val entries = SheprdJson.decodeFromString<List<Entry>>(
            """[
                {"id":1,"kind":{"type":"agent","text":"One"}},
                {"id":2,"kind":{"type":"user","text":"A steer"}},
                {"id":3,"kind":{"type":"turn","duration_ms":5,"end":"done","ended_ms":12}},
                {"id":4,"kind":{"type":"agent","text":"Partial"}},
                {"id":5,"kind":{"type":"turn","duration_ms":1,"end":"failed","ended_ms":14}},
                {"id":6,"kind":{"type":"agent","text":"Live"}}
            ]""",
        )
        val point = ResponsePoint(3, 12)
        assertEquals(mapOf(1L to point, 3L to point), ResponsePoint.points(entries))
    }
}
