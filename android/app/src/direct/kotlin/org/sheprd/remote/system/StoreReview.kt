package org.sheprd.remote.system

import android.app.Activity

/** Builds installed outside Google Play cannot be rated there, so they never ask. */
object StoreReview {
    const val AVAILABLE: Boolean = false

    suspend fun ask(
        @Suppress("UNUSED_PARAMETER") activity: Activity,
        @Suppress("UNUSED_PARAMETER") beforeShowing: suspend () -> Boolean,
    ) = Unit
}
