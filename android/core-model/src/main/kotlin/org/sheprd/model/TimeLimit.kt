package org.sheprd.model

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/**
 * When Sheprd stops the chat's agent, or that it did. The chat's computer
 * enforces it; this app only counts down to it.
 */
@Serializable
data class TimeLimit(
    /** By the computer's clock, in milliseconds since 1970. */
    @SerialName("ends_ms") val endsMs: Long,
    /** The time is up. The agent stays stopped until the person writes. */
    val reached: Boolean = false,
) {
    /** Whole seconds left, counting a started second as one. */
    fun left(nowMs: Long): Long = ((endsMs - nowMs).coerceAtLeast(0) + 999) / 1000

    /** The length to ask for to stop [step] seconds later than now set. */
    fun extended(nowMs: Long, step: Long = STEP): Long = (left(nowMs) + step).coerceAtMost(LONGEST)

    companion object {
        /** The lengths a phone offers, in seconds. */
        val CHOICES = listOf(15 * 60L, 30 * 60L, 3600L, 2 * 3600L, 4 * 3600L, 8 * 3600L)
        /** The one picked before the person picks another. */
        const val USUAL = 3600L
        /** What the line's menu adds at a tap. */
        const val STEP = 15 * 60L
        /** The longest one the computer takes: a week. */
        const val LONGEST = 7 * 24 * 3600L
        /** From here on the countdown is drawn as urgent. */
        const val URGENT = 60L

        /** [seconds] as a clock counts them down: `59:07`, or `1:00:00`. */
        fun clock(seconds: Long): String {
            fun two(value: Long) = value.toString().padStart(2, '0')
            val (hours, minutes, rest) = Triple(seconds / 3600, seconds / 60 % 60, seconds % 60)
            return if (hours > 0) "$hours:${two(minutes)}:${two(rest)}" else "$minutes:${two(rest)}"
        }

        /** A length as a choice names it: `15 min`, `1 hour`, `2 hours`. */
        fun name(seconds: Long): String = when (val hours = seconds / 3600) {
            0L -> "${seconds / 60} min"
            1L -> "1 hour"
            else -> "$hours hours"
        }

        /** [seconds] said aloud, in its two largest units. */
        fun spoken(seconds: Long): String =
            listOf(seconds / 3600 to "hour", seconds / 60 % 60 to "minute", seconds % 60 to "second")
                .filter { it.first > 0 }.take(2)
                .joinToString(" ") { (count, unit) -> if (count == 1L) "1 $unit" else "$count ${unit}s" }
                .ifEmpty { "0 seconds" }
    }
}
