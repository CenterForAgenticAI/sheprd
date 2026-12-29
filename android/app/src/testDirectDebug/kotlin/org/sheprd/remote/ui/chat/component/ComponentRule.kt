package org.sheprd.remote.ui.chat.component

import android.app.Application
import android.content.ComponentName
import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.Looper
import android.view.Window
import androidx.activity.ComponentActivity
import androidx.compose.ui.test.junit4.AndroidComposeTestRule
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.core.app.ApplicationProvider
import androidx.test.ext.junit.rules.ActivityScenarioRule
import java.io.File
import org.junit.rules.ExternalResource
import org.junit.rules.RuleChain
import org.robolectric.Shadows.shadowOf

internal typealias ComposeRule = AndroidComposeTestRule<ActivityScenarioRule<ComponentActivity>, ComponentActivity>

/** A rule for an empty activity, which the app's own manifest does not declare. */
internal fun composeRule(): ComposeRule = createAndroidComposeRule<ComponentActivity>()

internal fun ComposeRule.declared(): RuleChain = RuleChain.outerRule(
    object : ExternalResource() {
        override fun before() {
            val app = ApplicationProvider.getApplicationContext<Application>()
            shadowOf(app.packageManager).addActivityIfNotPresent(ComponentName(app.packageName, ComponentActivity::class.java.name))
        }
    },
).around(this)

/**
 * Waits for what a component's worker posts to the main thread. Here that is
 * the test's own thread, so nothing arrives unless it is let run.
 */
internal fun ComposeRule.awaits(condition: () -> Boolean) {
    waitUntil(TIMEOUT) {
        shadowOf(Looper.getMainLooper()).idle()
        condition()
    }
    waitForIdle()
}

/** A first start also loads the VM, the graphics, and the fonts. */
private const val TIMEOUT = 30_000L

/** The whole window as drawn, or a sheet's own [window], in the folder `-Psheprd.shots` names. */
internal fun ComposeRule.shoot(name: String, window: Window? = null) {
    val folder = System.getProperty("sheprd.shots") ?: return
    waitForIdle()
    runOnUiThread {
        val view = (window ?: activity.window).decorView
        val bitmap = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        view.draw(Canvas(bitmap))
        File(folder).mkdirs()
        File(folder, "$name.png").outputStream().use { bitmap.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }
}
