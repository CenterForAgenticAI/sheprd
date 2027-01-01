package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class ChatCreditTests {
    private fun fixture(): String {
        val path = "ios/SheprdRemoteCore/Tests/SheprdRemoteCoreTests/Fixtures/v2/chat_credit.json"
        return listOf(File("../../$path"), File("../$path"), File(path)).firstOrNull { it.exists() }?.readText()
            ?: error("chat_credit.json not found from ${File(".").absolutePath}")
    }

    @Test
    fun `the desktop's fixture decodes and reads as the desktop shows it`() {
        val credit = SheprdJson.decodeFromString<ChatCredit?>(fixture())!!
        assertEquals(DemoChatCredit.sample, credit)
        assertEquals("24h 50% · 11% chat", credit.line)
        assertEquals(CreditBasis.PARTLY, credit.basis)
        assertEquals("~0.4×", credit.factor("model", "sonnet"))
        assertEquals("~1.7×", credit.factor("effort", "max"))
        assertNull(credit.factor("model", "opus"))
        val suggestion = credit.suggestion!!
        assertEquals("Light task: Sonnet would likely do, at ~0.4× the credit.", suggestion.text)
        assertEquals("Use Sonnet", suggestion.action)
        assertEquals(ChatCommand.SetOptionChoice("model", "sonnet"), suggestion.command)
        val pace = credit.pace!!
        assertEquals("1.5×", pace.rate)
        assertEquals(1.5, pace.ratio, 1e-9)
        assertEquals(CreditPaceWindow.WEEKLY, pace.window)
        assertEquals("1d 4h", pace.runsOut)
        assertEquals("3d 12h", pace.resetsIn)
        assertFalse(pace.exhausted)
        assertEquals("1d 4h left", pace.line)
        assertTrue(credit.hint.contains("$4.12 at API prices"))
        assertTrue(credit.hint.contains("Using 1.5× your weekly credit pace; runs out in 1d 4h"))
        assertTrue(credit.hint.contains("This provider used 50% in the last 24 hours."))
    }

    @Test
    fun `day shows provider total and scales to the busiest clock hour`() {
        val day = SheprdJson.decodeFromString<ChatCredit>(fixture()).displayDay!!
        assertEquals(24, day.hours.size)
        assertEquals("24h 50%", day.label(null))
        assertEquals(0f, day.heights[1])
        assertEquals(1f, day.heights[15])
        assertEquals(0.5f, day.heights[16])
        assertTrue(day.label(15).endsWith(" · 8%"))
        assertEquals("now · 3%", day.label(23))
        assertEquals(day.label(null), day.label(24))
    }

    @Test
    fun `flat and incomplete days keep the credit line`() {
        val hour = ChatCredit.Day.Hour(1000, 0.0, "$0.00")
        fun credit(count: Int) = ChatCredit(hour = "$0.00", day = ChatCredit.Day("$0.00", List(count) { hour }))
        val flat = credit(24).displayDay!!
        assertEquals(List(24) { 0f }, flat.heights)
        assertEquals("24h $0.00", flat.label(null))
        assertNull(credit(23).displayDay)
        assertNull(credit(25).displayDay)
    }

    @Test
    fun `pace reads calmly when under budget and warns when spent`() {
        val calm = CreditPace(rate = "0.6×", ratio = 0.6, window = CreditPaceWindow.WEEKLY, resetsIn = "3d 12h")
        assertEquals("0.6× weekly", calm.line)
        assertEquals("Using 0.6× your weekly credit pace; lasts until reset in 3d 12h.", calm.hint)

        val spent = CreditPace(rate = "2.0×", ratio = 2.0, window = CreditPaceWindow.MONTHLY, resetsIn = "4d 2h", exhausted = true)
        assertEquals("Spent · resets in 4d 2h", spent.line)
        assertEquals("Monthly credit is spent; resets in 4d 2h.", spent.hint)
    }

    @Test
    fun `nothing known, missing parts, and unknown words still decode`() {
        assertNull(SheprdJson.decodeFromString<ChatCredit?>("null"))
        val bare = SheprdJson.decodeFromString<ChatCredit?>(
            """{"family":"x","prompt":null,"chat":null,"hour":"0.2%","basis":"someday","spans":0,"factors":{},"suggestion":null}""",
        )!!
        assertEquals("0.2% last hour", bare.line)
        assertNull(bare.displayDay)
        assertEquals(CreditBasis.ESTIMATED, bare.basis)
        val deep = SheprdJson.decodeFromString<CreditSuggestion>(
            """{"need":"deep","option":"model","choice":"opus","name":"Opus","factor":"~2.1×"}""",
        )
        assertEquals("Deep work: Opus may do better, at ~2.1× the credit.", deep.text)
    }

    @Test
    fun `factors read their number and tone`() {
        assertEquals(0.4, CreditFactor.value("~0.4×")!!, 1e-9)
        assertEquals(2.1, CreditFactor.value("2.1×")!!, 1e-9)
        assertNull(CreditFactor.value("lots"))
        assertEquals(CreditFactor.Tone.CHEAPER, CreditFactor.tone("~0.03×"))
        assertEquals(CreditFactor.Tone.DEARER, CreditFactor.tone("~1.7×"))
        assertEquals(CreditFactor.Tone.SAME, CreditFactor.tone("1×"))
        assertTrue(CreditFactor.estimated("~0.4×"))
        assertFalse(CreditFactor.estimated("0.4×"))
        assertEquals("about 0.4 times the credit", CreditFactor.spoken("~0.4×"))
        assertEquals("2.1 times the credit", CreditFactor.spoken("2.1×"))
    }

    @Test
    fun `the draft is sent in the body, cut to what the computer reads`() {
        assertEquals("""{"draft":"fix the typo"}""", SheprdJson.encodeToString(ChatCreditRequest.serializer(), ChatCreditRequest("fix the typo")))
        assertEquals("short", ChatCredit.draftForRequest("short"))
        val long = "é".repeat(ChatCredit.MAX_DRAFT_BYTES)
        val cut = ChatCredit.draftForRequest(long)
        assertEquals(ChatCredit.MAX_DRAFT_BYTES, cut.toByteArray(Charsets.UTF_8).size)
        // A four-byte character is never split.
        val emoji = "a" + "😀".repeat(ChatCredit.MAX_DRAFT_BYTES / 4)
        val emojiCut = ChatCredit.draftForRequest(emoji)
        assertTrue(emojiCut.toByteArray(Charsets.UTF_8).size <= ChatCredit.MAX_DRAFT_BYTES)
        assertFalse(Character.isHighSurrogate(emojiCut.last()))
    }

    @Test
    fun `the trigger changes with the model, the thinking level, and the turn`() {
        fun transcript(model: String, effort: String, status: TranscriptStatus) = Transcript(
            agent = "Claude",
            status = status,
            options = listOf(
                ConfigOption("model", "Model", OptionCategory.MODEL, kind = OptionKind.Select(listOf(Choice("opus", "Opus"), Choice("sonnet", "Sonnet")), model)),
                ConfigOption("effort", "Thinking", OptionCategory.THOUGHT_LEVEL, kind = OptionKind.Select(listOf(Choice("low", "Low"), Choice("max", "Max")), effort)),
                ConfigOption("mode", "Mode", OptionCategory.MODE, kind = OptionKind.Select(listOf(Choice("a", "A"), Choice("b", "B")), "a")),
            ),
        )
        val base = ChatCreditTrigger.of(transcript("opus", "low", TranscriptStatus.Idle))
        assertEquals(mapOf("model" to "opus", "effort" to "low"), base.settings)
        assertEquals(base, ChatCreditTrigger.of(transcript("opus", "low", TranscriptStatus.Idle)))
        assertNotEquals(base, ChatCreditTrigger.of(transcript("sonnet", "low", TranscriptStatus.Idle)))
        assertNotEquals(base, ChatCreditTrigger.of(transcript("opus", "max", TranscriptStatus.Idle)))
        assertNotEquals(base, ChatCreditTrigger.of(transcript("opus", "low", TranscriptStatus.Working)))
    }

    @Test
    fun `the demo shows a suggestion only while something is typed`() {
        assertNull(DemoChatCredit.forDraft("  ").suggestion)
        assertEquals("Sonnet", DemoChatCredit.forDraft("rename a variable").suggestion?.name)
    }
}
