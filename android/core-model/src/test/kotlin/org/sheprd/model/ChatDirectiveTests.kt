package org.sheprd.model

import kotlinx.serialization.Serializable
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

/**
 * Runs `chat_directives.json`, the cases the computer's `sheprd_chat_protocol::directive` and
 * the iPhone app's `ChatDirective` run too.
 */
class ChatDirectiveTests {
    @Serializable
    data class Written(
        val kind: String,
        val name: String? = null,
        val text: String? = null,
        val closed: Boolean? = null,
        val title: String? = null,
    )

    @Serializable
    data class Case(val line: String, val directive: Written? = null)

    @Serializable
    data class End(val line: String, val end: String? = null)

    @Serializable
    data class Fixture(val lines: List<Case>, val bubble_ends: List<End>)

    private fun fixture(): Fixture {
        val path = "ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/chat_directives.json"
        val file = listOf(File("../../$path"), File("../$path"), File(path)).firstOrNull { it.exists() }
            ?: error("$path not found from ${File(".").absolutePath}")
        return SheprdJson.decodeFromString<Fixture>(file.readText())
    }

    private fun written(directive: ChatDirective?): Written? = when (directive) {
        null -> null
        ChatDirective.Close -> Written("close")
        is ChatDirective.Screen -> Written("screen", name = directive.effect.wire)
        is ChatDirective.Cue -> Written("cue", name = directive.name)
        is ChatDirective.Interaction -> Written("interaction", name = directive.kind.wire, title = directive.title)
        is ChatDirective.Bubble ->
            Written("bubble", name = directive.effect.wire, text = directive.text, closed = directive.closed)
    }

    @Test
    fun everyLineReadsAsTheSharedCasesSay() {
        val cases = fixture().lines
        assertTrue(cases.size > 20)
        for (case in cases) assertEquals(case.line, case.directive, written(ChatDirective.of(case.line)))
    }

    @Test
    fun everyBubbleEndsWhereTheSharedCasesSay() {
        for (case in fixture().bubble_ends) assertEquals(case.line, case.end, ChatDirective.bubbleEnd(case.line))
    }

    @Test
    fun aBubbleWrittenOnOneLineStillPlays() {
        val message = AgentMessage.parse("Before\n:::slam loud Rotate the `centralus` key. :::\nAfter")
        assertEquals(3, message.parts.size)
        assertEquals(
            AgentMessage.Part.Bubble(BubbleEffect.LOUD, listOf(MarkdownBlock.Paragraph("Rotate the `centralus` key."))),
            message.parts[1],
        )
        val ended = AgentMessage.parse(":::gentle\nOne line,\nand the last. :::\nAfter")
        assertEquals(BubbleEffect.GENTLE, (ended.parts[0] as AgentMessage.Part.Bubble).effect)
        assertEquals(AgentMessage.Part.Markdown(listOf(MarkdownBlock.Paragraph("After"))), ended.parts.last())
    }

    @Test
    fun aCodeFenceOpenedBesideTheEffectNameClosesInsideTheBubble() {
        for (text in listOf(":::slam ```text\nalpha\n```\n:::\nAfter", ":::slam ```text\n:::\n```\n:::\nAfter")) {
            val message = AgentMessage.parse(text)
            assertEquals(text, 2, message.parts.size)
            assertEquals(text, BubbleEffect.SLAM, (message.parts[0] as AgentMessage.Part.Bubble).effect)
            assertEquals(text, AgentMessage.Part.Markdown(listOf(MarkdownBlock.Paragraph("After"))), message.parts.last())
        }
    }
}
