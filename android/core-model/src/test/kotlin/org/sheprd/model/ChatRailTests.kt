package org.sheprd.model

import java.io.File
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatRailTests {
    private fun fixture(name: String) = File("../../ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/$name").readText()

    private fun rail(json: String) =
        (SheprdJson.decodeFromString<LiveEvent>("""{"type":"chat_rail","pane":"p1","rail":$json}""") as LiveEvent.ChatRailEvent).rail

    @Test
    fun `the computer's message reads whole`() {
        val event = SheprdJson.decodeFromString<LiveEvent>(fixture("chat_rail.json")) as LiveEvent.ChatRailEvent
        assertEquals("p1", event.pane)
        val panel = event.rail.panels.single()
        assertEquals(17, panel.body.size)
        assertEquals(RailBadge("2 failed", RailTone.DANGER), panel.badge)
        assertEquals(212L, panel.belowHeader?.value)
        val list = panel.body.filterIsInstance<RailComponent.Rows>().single()
        assertEquals(RailAction.Draft("Fix restores_tabs"), list.items.single().action)
        val (fix, merge) = panel.body.filterIsInstance<RailComponent.Actions>().single().buttons
        assertFalse(fix.conditional)
        assertTrue(merge.conditional)
        assertEquals(7, (merge.action as RailAction.MergePullRequest).pull.number)
        assertEquals(RailTone.SUCCESS, panel.body.filterIsInstance<RailComponent.Table>().single().rows[0][1].badge)
        val shared = event.rail.worktreePanels.single()
        assertTrue(shared.automation)
        assertEquals("nightly.luau", shared.owner)
        assertEquals(listOf("chat-run-tests", "worktree-nightly"), event.rail.all.map { it.key })
    }

    @Test
    fun `a group's fold is named by its id, else its title`() {
        val read = rail(
            """{"panels":[{"id":"t","title":"T","body":[{"type":"group","id":"g","title":"Later","items":[]},{"type":"group","title":"Later","items":[]}]}]}""",
        )
        assertEquals(listOf("g", "Later"), read.panels.single().body.map { (it as RailComponent.Group).key })
    }

    @Test
    fun `only the part this app cannot read is left out`() {
        val read = rail(
            """{"later":1,"panels":[{"title":"no id"},{"id":"a","title":"A","badge":{"text":"x","tone":"plaid"},"body":[
            {"type":"hologram"},{"type":"text","text":"odd","tone":"plaid"},{"type":"text","text":"kept","new":true},
            {"type":"list","items":[{"title":"one","dot":"plaid"},{"title":"two","action":{"kind":"beam"}},{"title":"three"}]},
            {"type":"actions","buttons":[{"label":"Beam","action":{"kind":"beam"}},{"label":"No","action":{"kind":"open_url","url":"http://a.example"}},
             {"label":"Bad","action":{"kind":"merge_pull_request","url":"https://evil.example/a/b/pull/1"}},{"label":"Copy","action":{"kind":"copy","text":"c"},"when":[{"kind":"later"}]}]},
            {"type":"table","columns":["A","B"],"rows":[[{"text":"x","tone":"plaid"},"y"]]}]}]}""",
        )
        val panel = read.panels.single()
        assertEquals(RailBadge("x"), panel.badge)
        assertEquals(listOf("Text", "Text", "Rows", "Actions", "Table"), panel.body.map { it::class.simpleName })
        assertEquals(listOf("one", "two", "three"), (panel.body[2] as RailComponent.Rows).items.map { it.title })
        val button = (panel.body[3] as RailComponent.Actions).buttons.single()
        assertEquals("Copy", button.label)
        assertTrue(button.conditional)
        assertEquals(listOf(RailCell("x", RailTone.NORMAL), RailCell("y")), (panel.body[4] as RailComponent.Table).rows.single())
        assertTrue(rail("null").isEmpty)
    }

    @Test
    fun `a chat asks for its rail and nothing else does`() {
        fun asked(view: LiveView) = "rail" in LiveRequest.Subscribe(view).toJsonObject()
        assertTrue(asked(LiveView.Chat("p1")))
        assertFalse(asked(LiveView.Home))
        assertTrue("\"rail\"" in Json.parseToJsonElement(fixture("subscribe_chat.json")).toString())
    }

    private fun checks(vararg dots: RailTone, id: String = "checks") = ChatRail(
        listOf(RailPanel("run", "Tests", body = listOf(RailComponent.Rows(id, dots.map { RailListItem("t", dot = it, value = "v") })))),
    )

    private val pull = ChatPullRequest(number = 7, repo = "acme/forecast")

    @Test
    fun `the verdict counts failed checks and a pull request that needs attention`() {
        val both = RailVerdict.of(checks(RailTone.DANGER, RailTone.SUCCESS), pull, Home.PullRequest.Tone.ATTENTION)
        assertEquals("2 things to fix", both?.headline)
        assertEquals(listOf(null, "chat-run"), both?.rows?.map { it.panel })
        assertEquals("1 thing to fix", RailVerdict.of(checks(RailTone.DANGER), pull, Home.PullRequest.Tone.WAITING)?.headline)
    }

    @Test
    fun `with nothing to fix it says how things stand, or stays away`() {
        assertNull(RailVerdict.of(checks(RailTone.SUCCESS), null, null))
        assertNull(RailVerdict.of(ChatRail(), pull, Home.PullRequest.Tone.READY))
        // Another list's red dot is not a failed check, and an unread state is not a verdict.
        assertNull(RailVerdict.of(checks(RailTone.DANGER, id = "risks"), pull, Home.PullRequest.Tone.OTHER))
        assertNull(RailVerdict.of(ChatRail(), null, null))
    }
}
