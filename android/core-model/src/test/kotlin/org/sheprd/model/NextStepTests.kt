package org.sheprd.model

import kotlinx.serialization.json.boolean
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Test

class NextStepTests {
    private fun visibleText(message: AgentMessage): String = message.parts.joinToString("\n") { part ->
        when (part) {
            is AgentMessage.Part.Markdown -> part.blocks.joinToString("\n") { it.toString() }
            is AgentMessage.Part.Bubble -> part.blocks.joinToString("\n") { it.toString() }
            is AgentMessage.Part.Interaction -> part.interaction.toString()
            is AgentMessage.Part.Cue -> part.cue.wire
            is AgentMessage.Part.Buttons -> part.buttons.joinToString("\n") { it.markdown }
        }
    }

    @Test
    fun parsesAndHidesTheNextLine() {
        val message = AgentMessage.parse("All tests pass.\n\n::next Commit and open a PR")
        assertEquals("Commit and open a PR", message.next)
        assertFalse(visibleText(message).contains("::next"))
        assertFalse(visibleText(message).contains("Commit and open"))
    }

    @Test
    fun lastSuggestionWinsAndEmptyOrLongOnesAreHiddenButIgnored() {
        assertEquals("Second", AgentMessage.parse("::next First\nText\n::next Second").next)
        val bare = AgentMessage.parse("Done.\n::next Push it\n::next")
        assertEquals("Push it", bare.next)
        assertFalse(visibleText(bare).contains("::next"))

        val long = "x".repeat(NextStep.MAX_CHARS + 1)
        val tooLong = AgentMessage.parse("Done.\n::next $long")
        assertNull(tooLong.next)
        assertFalse(visibleText(tooLong).contains("xxx"))
        assertEquals("Keep", AgentMessage.parse("::next Keep\n::next $long").next)

        // The limit counts characters, not UTF-16 units.
        val emoji = "🚀".repeat(NextStep.MAX_CHARS)
        assertEquals(emoji, AgentMessage.parse("::next $emoji").next)
    }

    @Test
    fun followsTheDirectiveLineRules() {
        assertEquals("Run it", AgentMessage.parse("   ::next   Run it  \r").next)
        assertEquals("Run it", AgentMessage.parse("::next\tRun it").next)
        assertNull(AgentMessage.parse("    ::next Indented is code").next)
        assertNull(AgentMessage.parse("\t::next Tab is not a directive").next)
        assertNull(AgentMessage.parse("::nextstep Not this").next)
        assertNull(AgentMessage.parse("Say ::next Not mid-line").next)
        assertNull(NextStep.fromLine("::nextstep"))
        assertEquals("", NextStep.fromLine("::next"))
        assertEquals("", NextStep.fromLine("::next   "))
    }

    @Test
    fun ignoresLinesInCodeFences() {
        val message = AgentMessage.parse("```\n::next In code\n```\n~~~~\n::next Tilde\n~~~~")
        assertNull(message.next)
        assertEquals(true, visibleText(message).contains("::next In code"))
        assertEquals("Outside", AgentMessage.parse("```\n::next In code\n```\n::next Outside").next)
    }

    @Test
    fun countsAndHidesLinesInsideBlocks() {
        val bubble = AgentMessage.parse(":::gentle\nShipped.\n::next Open the PR\n:::")
        assertEquals("Open the PR", bubble.next)
        assertFalse(visibleText(bubble).contains("Open the PR"))

        val card = AgentMessage.parse(":::progress Deploy\nstep: done\n::next Watch the logs\n:::")
        assertEquals("Watch the logs", card.next)
        assertFalse(visibleText(card).contains("Watch the logs"))

        val fencedInBubble = AgentMessage.parse(":::gentle\n```\n::next Code\n```\n:::")
        assertNull(fencedInBubble.next)
    }

    @Test
    fun rowLinesNeverShowTheSuggestion() {
        assertEquals("Done.", AgentMessage.rowLine("Done.\n::next Commit and open a PR"))
        // The daemon's excerpt is already flattened to one line.
        assertEquals("Tests pass.", AgentMessage.rowLine("Tests pass. ::next Commit and open a PR"))
        assertEquals("", AgentMessage.rowLine("::next Commit"))
        assertEquals("Use `::next` lines", AgentMessage.rowLine("Use `::next` lines"))
    }

    private fun agent(id: Long, text: String) = Entry(id, EntryKind.Agent(text))
    private fun user(id: Long, text: String) = Entry(id, EntryKind.User(text))
    private fun tool(id: Long) = Entry(id, EntryKind.ToolEntry(callId = "c$id", title = "Run tests"))

    private fun idle(vararg entries: Entry) =
        Transcript(agent = "Claude", entries = entries.toList(), status = TranscriptStatus.Idle)

    @Test
    fun latestTakesTheLastAgentMessageUnlessThePersonAnswered() {
        val suggested = agent(2, "Done.\n::next Commit")
        assertEquals(NextStep(2, "Commit"), NextStep.latest(listOf(user(1, "Fix"), suggested)))
        // Tool calls, thoughts, and turn ends after it are fine.
        assertEquals(
            NextStep(2, "Commit"),
            NextStep.latest(
                listOf(
                    suggested,
                    tool(3),
                    Entry(4, EntryKind.Thought("hmm")),
                    Entry(5, EntryKind.TurnEntry(durationMs = 10, end = TurnEnd.entries.first())),
                ),
            ),
        )
        assertNull(NextStep.latest(listOf(suggested, user(3, "No, wait"))))
        assertNull(
            NextStep.latest(listOf(suggested, Entry(3, EntryKind.Image(Author.USER, ChatImage("AA==", "image/png"))))),
        )
        // Only the latest agent message counts.
        assertNull(NextStep.latest(listOf(suggested, tool(3), agent(4, "One more thing."))))
        assertNull(NextStep.latest(emptyList()))
    }

    @Test
    fun shownOnlyWhenTheTurnEndedAndTheComposerIsEmpty() {
        val chat = idle(user(1, "Fix"), agent(2, "Done.\n::next Commit"))
        assertEquals(NextStep(2, "Commit"), NextStep.shown(chat, composerEmpty = true))

        assertNull(NextStep.shown(null, composerEmpty = true))
        assertNull(NextStep.shown(chat, composerEmpty = false))
        assertNull(NextStep.shown(chat, composerEmpty = true, dictating = true))
        assertNull(NextStep.shown(chat, composerEmpty = true, dismissedEntry = 2))
        assertEquals(NextStep(2, "Commit"), NextStep.shown(chat, composerEmpty = true, dismissedEntry = 1))

        assertNull(NextStep.shown(chat.copy(status = TranscriptStatus.Working), composerEmpty = true))
        assertNull(NextStep.shown(chat.copy(status = TranscriptStatus.Starting), composerEmpty = true))
        assertNull(NextStep.shown(chat.copy(turn = Turn(startedMs = 1)), composerEmpty = true))
        assertNull(NextStep.shown(chat.copy(readOnly = true), composerEmpty = true))
        assertNull(
            NextStep.shown(chat.copy(permissions = listOf(Permission(id = 7, title = "Push?"))), composerEmpty = true),
        )
        assertNull(NextStep.shown(chat.copy(queued = listOf(Queued(id = "q", text = "Next"))), composerEmpty = true))
    }

    @Test
    fun demoChatOffersASuggestion() {
        val transcript = DemoData.transcript("c1")
        assertEquals("Commit and open a PR", NextStep.shown(transcript, composerEmpty = true)?.text)
    }

    @Test
    fun everyPromptSaysTheAppShowsSuggestions() {
        val json = ChatCommand.Prompt("hi", listOf("upload-1")).toJsonObject()
        assertEquals("prompt", json["command"]!!.jsonPrimitive.content)
        val origin = json["origin"]!!.jsonObject
        assertEquals("phone_app", origin["device"]!!.jsonPrimitive.content)
        assertEquals("other", origin["via"]!!.jsonPrimitive.content)
        assertEquals(true, origin["suggests"]!!.jsonPrimitive.boolean)
        assertNull(ChatCommand.Cancel.toJsonObject()["origin"])
    }

    @Test
    fun sealedAlertOffersNextOnlyOnFinishedTurns() {
        fun alert(kind: String, next: String) = SheprdJson.decodeFromString(
            SealedAlert.serializer(),
            """{"v":1,"kind":"$kind","computer":"9E92","pane":"w1","title":"Done","body":"B","next":"$next"}""",
        )
        assertEquals("Commit and open a PR", alert("turn_ended", "Commit and open a PR").nextStep)
        assertNull(alert("question", "Commit").nextStep)
        assertNull(alert("turn_ended", "  ").nextStep)
        assertNull(alert("turn_ended", "x".repeat(NextStep.MAX_CHARS + 1)).nextStep)
        assertNull(
            SheprdJson.decodeFromString(
                SealedAlert.serializer(),
                """{"v":1,"kind":"turn_ended","computer":"9E92","pane":"w1"}""",
            ).nextStep,
        )
    }

    @Test
    fun theNotificationShowsTheWholeSuggestionItsActionSends() {
        val long = "Commit, push over HTTPS, open the pull request against main, and watch CI"
        assertEquals("↑ Send next step", NextStep.actionTitle(long))
        assertEquals("Tests pass.\nNext: $long", NextStep.notificationBody("Tests pass.", long))
        assertEquals("↑ Commit and open a PR", NextStep.actionTitle("Commit  and open\na PR"))
        assertEquals("Tests pass.", NextStep.notificationBody("Tests pass.", null))
        val fits = "x".repeat(NextStep.ACTION_TITLE_CHARS)
        assertEquals("↑ $fits", NextStep.actionTitle(fits))
        assertEquals("↑ Send next step", NextStep.actionTitle(fits + "y"))
    }
}
