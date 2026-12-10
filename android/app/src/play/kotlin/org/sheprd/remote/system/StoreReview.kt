package org.sheprd.remote.system

import android.app.Activity
import android.util.Log
import com.google.android.play.core.ktx.launchReview
import com.google.android.play.core.ktx.requestReview
import com.google.android.play.core.review.ReviewManagerFactory
import kotlinx.coroutines.CancellationException

/** Google Play's own rating prompt, in the build Google Play installs. */
object StoreReview {
    const val AVAILABLE: Boolean = true

    /**
     * Asks Google Play to show its prompt, which it may decline without saying so.
     * [beforeShowing] runs once Play is ready, and returns false to call it off.
     */
    suspend fun ask(activity: Activity, beforeShowing: suspend () -> Boolean) {
        val manager = ReviewManagerFactory.create(activity)
        try {
            val info = manager.requestReview()
            if (beforeShowing()) manager.launchReview(activity, info)
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: RuntimeException) {
            // No Play Store here, or it is not answering: a later visit tries again.
            // Not only ReviewException: failing to reach the store throws a type
            // private to the library.
            Log.i("StoreReview", "Google Play did not take the rating request", error)
        }
    }
}
