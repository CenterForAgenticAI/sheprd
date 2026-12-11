package org.sheprd.remote.ui.chat.component

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * A control's value as the person sees it, ahead of what the component last
 * drew: it shows a change at once, while the component hears of it and draws
 * a moment later.
 */
@Stable
internal class Field<T : Any>(drawn: T) {
    var value: T by mutableStateOf(drawn)
        private set

    fun change(to: T) {
        value = to
    }

    /**
     * Takes the [value] drawn, unless the component is still [busy] with a
     * change. Once it answered all of them, another value than the person's
     * is its own choice, as when it refuses an edit.
     */
    fun drew(value: T, busy: Boolean) {
        if (!busy) this.value = value
    }
}
