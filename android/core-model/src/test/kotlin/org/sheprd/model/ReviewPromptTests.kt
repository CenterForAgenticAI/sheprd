package org.sheprd.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class ReviewPromptTests {
    private fun day(count: Int): Long = 1_800_000_000_000L + count * 86_400_000L

    private fun ReviewPrompt.use(from: Int, days: Int = 5, reads: Int = 10): ReviewPrompt {
        var next = this
        repeat(days) { next = next.used((from + it).toLong()) }
        repeat(reads) { next = next.readFinishedChat() }
        return next
    }

    @Test fun asksOnlyAfterEnoughDaysAndChats() {
        assertFalse(ReviewPrompt().use(from = 0, days = 4).due(day(4)))
        val fewReads = ReviewPrompt().use(from = 0, reads = 9)
        assertFalse(fewReads.due(day(4)))
        assertTrue(fewReads.readFinishedChat().due(day(4)))
    }

    @Test fun aDayCountsOnce() {
        assertEquals(1, ReviewPrompt().used(3).used(3).used(3).days)
    }

    @Test fun troubleHoldsItBackForAWeek() {
        // An older crash, reported late, does not shorten the wait.
        val prompt = ReviewPrompt().use(from = 0).hadTrouble(day(5)).hadTrouble(day(1))
        assertFalse(prompt.due(day(11)))
        assertTrue(prompt.due(day(12)))
    }

    @Test fun askingAgainTakesMonthsAndFreshUse() {
        val asked = ReviewPrompt().use(from = 0).didAsk(day(5))
        assertFalse(asked.due(day(200)))
        val used = asked.use(from = 6)
        assertFalse(used.due(day(124)))
        assertTrue(used.due(day(125)))
    }

    @Test fun survivesSaving() {
        val prompt = ReviewPrompt().use(from = 0).hadTrouble(day(2)).didAsk(day(9))
        val saved = SheprdJson.encodeToString(ReviewPrompt.serializer(), prompt)
        assertEquals(prompt, SheprdJson.decodeFromString(ReviewPrompt.serializer(), saved))
    }

    @Test fun theIssueFormCarriesVersionsOnly() {
        assertEquals(
            "https://github.com/sheprd-labs/sheprd/issues/new?template=mobile_report.yml&version=1.0.0&system=Android%2016",
            AppFeedback.issueUrl("1.0.0", "Android 16"),
        )
    }
}
