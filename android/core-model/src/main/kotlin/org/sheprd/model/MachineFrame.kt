package org.sheprd.model

/** Response of `GET /api/v2/machines/{name}/frame`. */
sealed class MachineFrameResult {
    abstract val hash: String
    abstract val screenWidth: Int
    abstract val screenHeight: Int

    data class Image(
        val jpeg: ByteArray,
        override val hash: String,
        override val screenWidth: Int,
        override val screenHeight: Int,
    ) : MachineFrameResult()

    data class Unchanged(
        override val hash: String,
        override val screenWidth: Int,
        override val screenHeight: Int,
    ) : MachineFrameResult()
}

enum class MachineStreamMode(val label: String) {
    LIVE("Live"),
    SLOW("Eco"),
    ON_ACTION("On action"),
    PAUSED("Paused"),
    ;

    val pollsPeriodically: Boolean
        get() = this == LIVE || this == SLOW
}

/**
 * Adaptive pacing and width controller for mobile VM streaming:
 * fast (~0.5s) while the screen changes, backing off to 3s when idle,
 * with an Eco (2.5s–5s, 480px q=45) mode for cellular/low-bandwidth links.
 */
class MachineFramePacer(
    initialMode: MachineStreamMode = MachineStreamMode.LIVE,
    var width: Int = 640,
) {
    var mode: MachineStreamMode = initialMode
        private set
    var resumeMode: MachineStreamMode = if (initialMode == MachineStreamMode.PAUSED) MachineStreamMode.LIVE else initialMode
        private set
    var unchangedStreak: Int = 0
        private set

    fun setMode(next: MachineStreamMode) {
        if (next != MachineStreamMode.PAUSED) {
            resumeMode = next
        }
        mode = next
        unchangedStreak = 0
    }

    fun toggleSpeed() {
        val next = when (mode) {
            MachineStreamMode.LIVE -> MachineStreamMode.SLOW
            MachineStreamMode.SLOW -> MachineStreamMode.ON_ACTION
            MachineStreamMode.ON_ACTION, MachineStreamMode.PAUSED -> MachineStreamMode.LIVE
        }
        setMode(next)
    }

    fun togglePause() {
        if (mode == MachineStreamMode.PAUSED) setMode(resumeMode) else setMode(MachineStreamMode.PAUSED)
    }

    fun requestParams(expanded: Boolean): Pair<Int, Int> = when (mode) {
        MachineStreamMode.SLOW -> width.coerceIn(256, 480) to 45
        MachineStreamMode.ON_ACTION ->
            if (expanded) width.coerceIn(320, 1088) to 70 else width.coerceIn(320, 640) to 65
        MachineStreamMode.LIVE, MachineStreamMode.PAUSED ->
            if (expanded) width.coerceIn(320, 1088) to 65 else width.coerceIn(256, 640) to 55
    }

    fun record(changed: Boolean, rttMs: Long, expanded: Boolean): Long {
        val cap = when {
            mode == MachineStreamMode.SLOW -> 480
            expanded -> 1088
            else -> 640
        }
        width = when {
            rttMs > 600L -> ((width * 3) / 4).coerceAtLeast(256)
            rttMs < 200L -> (width + 64).coerceAtMost(cap)
            else -> width
        }
        unchangedStreak = if (changed) 0 else (unchangedStreak + 1).coerceAtMost(8)
        return nextDelayMs()
    }

    fun nextDelayMs(): Long = when (mode) {
        MachineStreamMode.PAUSED, MachineStreamMode.ON_ACTION -> 60_000L
        MachineStreamMode.LIVE -> (LIVE_FAST_MS shl unchangedStreak.coerceAtMost(4)).coerceAtMost(LIVE_MAX_IDLE_MS)
        MachineStreamMode.SLOW -> (SLOW_FAST_MS shl unchangedStreak.coerceAtMost(2)).coerceAtMost(SLOW_MAX_IDLE_MS)
    }

    companion object {
        const val LIVE_FAST_MS = 500L
        const val LIVE_MAX_IDLE_MS = 3_000L
        const val SLOW_FAST_MS = 2_500L
        const val SLOW_MAX_IDLE_MS = 5_000L
    }
}
