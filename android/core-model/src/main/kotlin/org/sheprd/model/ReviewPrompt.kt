package org.sheprd.model

import java.net.URLEncoder
import kotlinx.serialization.Serializable

/**
 * When to ask the store for its rating prompt: after enough use, never soon after
 * trouble, and rarely. It counts on this phone only, and never asks what the person
 * thinks first: Google Play forbids that question and Apple disallows custom review
 * prompts. iOS keeps the same rules in `ReviewPrompt.swift`.
 */
@Serializable
data class ReviewPrompt(
    /** Days of use and chats read since the last time it asked. */
    val days: Int = 0,
    val reads: Int = 0,
    /** The last day of use, as a count of local days since the epoch. */
    val lastDay: Long? = null,
    val askedMs: Long? = null,
    val troubleMs: Long? = null,
) {
    /** The app came to the front on [day]. */
    fun used(day: Long): ReviewPrompt = if (day == lastDay) this else copy(days = days + 1, lastDay = day)

    /** The person left a chat whose agent had finished. */
    fun readFinishedChat(): ReviewPrompt = copy(reads = reads + 1)

    /** The app crashed, or lost the computer being read, at [atMs]. */
    fun hadTrouble(atMs: Long): ReviewPrompt = copy(troubleMs = maxOf(troubleMs ?: atMs, atMs))

    /** The store was asked; asking again takes as much use as the first time. */
    fun didAsk(nowMs: Long): ReviewPrompt = copy(askedMs = nowMs, days = 0, reads = 0)

    fun due(nowMs: Long): Boolean =
        days >= DAYS_NEEDED && reads >= READS_NEEDED &&
            (askedMs == null || nowMs - askedMs >= BETWEEN_ASKS_MS) &&
            (troubleMs == null || nowMs - troubleMs >= AFTER_TROUBLE_MS)

    companion object {
        private const val DAY_MS = 86_400_000L
        const val DAYS_NEEDED = 5
        const val READS_NEEDED = 10
        const val BETWEEN_ASKS_MS = 120 * DAY_MS
        const val AFTER_TROUBLE_MS = 7 * DAY_MS
    }
}

/** Where Settings sends what people think of the app. */
object AppFeedback {
    /** The published app, whatever suffix this build's own id has. */
    const val PLAY_PACKAGE = "org.sheprd.remote"
    const val STORE_URL = "https://play.google.com/store/apps/details?id=$PLAY_PACKAGE"

    /**
     * The short GitHub form for the phone apps. Issues are public, so it fills in
     * versions only, never a computer's name or a chat's words.
     */
    fun issueUrl(version: String, system: String): String =
        "https://github.com/sheprd-labs/sheprd/issues/new?template=mobile_report.yml" +
            "&version=${encode(version)}&system=${encode(system)}"

    private fun encode(value: String): String = URLEncoder.encode(value, "UTF-8").replace("+", "%20")
}
