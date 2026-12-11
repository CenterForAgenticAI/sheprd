package org.sheprd.remote.ui.chat.component

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** Values sent but not yet drawn back by the component. */
private const val MAX_PENDING = 64

/**
 * Tells a value the component drew back late from one it chose itself: a
 * field shows what is typed at once, while the component hears of it and
 * draws a moment later. As the desktop's `Echo`.
 */
internal class Echo<T>(private var seen: T) {
    private val pending = ArrayDeque<T>()

    fun sent(value: T) {
        if (pending.size == MAX_PENDING) pending.removeFirst()
        pending.addLast(value)
    }

    /** Whether [value] is new and was not sent, so the field takes it. */
    fun chose(value: T): Boolean {
        if (seen == value) return false
        seen = value
        val index = pending.indexOf(value)
        repeat(if (index < 0) pending.size else index + 1) { pending.removeFirst() }
        return index < 0
    }
}

/** A control's value as the person sees it, ahead of what the component last drew. */
@Stable
internal class Field<T : Any>(drawn: T) {
    private val echo = Echo(drawn)
    var value: T by mutableStateOf(drawn)
        private set

    fun change(to: T) {
        value = to
        echo.sent(to)
    }

    /** Takes [value] when the component chose it. */
    fun drew(value: T) {
        if (echo.chose(value)) this.value = value
    }
}
