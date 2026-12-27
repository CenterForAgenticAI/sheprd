package org.sheprd.remote.ui.chat

import android.app.Application
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.AnimatedImageDrawable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.robolectric.shadows.ShadowLooper
import org.sheprd.model.AppAppearance
import org.sheprd.model.Author
import org.sheprd.model.ChatImage
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.theme.SheprdTheme
import java.util.Base64
import java.util.concurrent.TimeUnit

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h300dp-xhdpi")
class AnimatedPictureTests {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    @Test fun aGifThatPlaysOnceLoopsWithoutEnd() {
        val animation = decodeAnimation(Base64.getDecoder().decode(MOVING), 40)
        assertNotNull(animation)
        assertEquals(AnimatedImageDrawable.REPEAT_INFINITE, animation!!.repeatCount)
        assertEquals(40 to 30, animation.intrinsicWidth to animation.intrinsicHeight)
    }

    @Test fun aStillOrABrokenFileHasNoAnimation() {
        assertNull(decodeAnimation(Base64.getDecoder().decode(STILL), 40))
        assertNull(decodeAnimation("GIF89a, but not really".toByteArray(), 40))
    }

    @Test fun theChatAndItsViewerSayAPictureIsAGif() {
        val picture = ChatPicture(1, Author.AGENT, ChatImage(MOVING, "image/gif"), "Typing animation")
        compose.setContent {
            SheprdTheme(appearance = AppAppearance.LIGHT) {
                Surface {
                    Column(Modifier.padding(Tokens.Space.l)) {
                        ChatPictureRow(picture) {}
                        Surface(color = Color.Black) { PicturePosition(1, 5, picture.image.mimeType) }
                    }
                }
            }
        }
        compose.waitUntil(5_000) { compose.onAllNodes(hasText("GIF")).fetchSemanticsNodes().isNotEmpty() }
        compose.onNodeWithContentDescription("Typing animation").assertExists()
        compose.onNodeWithText("2 of 5 · GIF").assertExists()
        compose.shoot("android-gif")
    }

    @Test fun aGifMovesInTheChat() {
        val picture = ChatPicture(2, Author.AGENT, ChatImage(MOVING, "image/gif"), "Moving")
        compose.setContent { ChatPictureRow(picture) {} }
        val seen = mutableSetOf<Color>()
        compose.waitUntil(10_000) {
            Thread.sleep(20)
            ShadowLooper.idleMainLooper(20, TimeUnit.MILLISECONDS)
            val row = compose.onAllNodesWithContentDescription("Moving").fetchSemanticsNodes().firstOrNull()
            if (row != null) {
                val view = compose.activity.window.decorView
                val drawn = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
                view.draw(Canvas(drawn))
                val at = row.boundsInWindow
                val color = Color(drawn.getPixel(at.center.x.toInt(), (at.top + at.height / 8).toInt()))
                if (color.red > 0.8f && color.blue < 0.2f) seen += Color.Red
                if (color.blue > 0.8f && color.red < 0.2f) seen += Color.Blue
            }
            seen.size == 2
        }
    }

    private companion object {
        /** Red, then blue, 100 ms each, 80×60, with no repeat of its own. */
        const val MOVING = "R0lGODlhUAA8APf/MQAA//4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP" +
        "4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4A" +
        "AP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP" +
        "4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4A" +
        "AP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP" +
        "4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4A" +
        "AP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP" +
        "4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4A" +
        "AP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP" +
        "4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAP4AAAD/ACH5BAUKAAIALAAAAABQADwAgQAA//4AAAD/AP///whxAAMIHEiwoMGDCBMq" +
        "XMiwocOHECNKnEixosWLGDNq3Mixo8ePIEOKHEmypMmTKFOqXMmypcuXMGPKnEmzps2bOHPq3Mmzp8+fQIMKHUq0qNGjSJMqXcq0qdOnUKNKnU" +
        "q1qtWrWLNq3cq1q9evYMO+DAgAIfkEBQoA/wAsAAAAAFAAPAAACHEAAQgcSLCgwYMIEypcyLChw4cQI0qcSLGixYsYM2rcyLGjx48gQ4ocSbKk" +
        "yZMoU6pcybKly5cwY8qcSbOmzZs4c+rcybOnz59AgwodSrSo0aNIkypdyrSp06dQo0qdSrWq1atYs2rdyrWr169gw74MCAA7"

        /** One red frame, 80×60. */
        const val STILL = "R0lGODlhUAA8APcfMQAAACQAAEgAAGwAAJAAALQAANgAAPwAAAAkACQkAEgkAGwkAJAkALQkANgkAPwkAABIACRIAEhIAGxIAJBIALRIANhIAP" +
        "xIAABsACRsAEhsAGxsAJBsALRsANhsAPxsAACQACSQAEiQAGyQAJCQALSQANiQAPyQAAC0ACS0AEi0AGy0AJC0ALS0ANi0APy0AADYACTYAEjY" +
        "AGzYAJDYALTYANjYAPzYAAD8ACT8AEj8AGz8AJD8ALT8ANj8APz8AAAAVSQAVUgAVWwAVZAAVbQAVdgAVfwAVQAkVSQkVUgkVWwkVZAkVbQkVd" +
        "gkVfwkVQBIVSRIVUhIVWxIVZBIVbRIVdhIVfxIVQBsVSRsVUhsVWxsVZBsVbRsVdhsVfxsVQCQVSSQVUiQVWyQVZCQVbSQVdiQVfyQVQC0VSS0" +
        "VUi0VWy0VZC0VbS0Vdi0Vfy0VQDYVSTYVUjYVWzYVZDYVbTYVdjYVfzYVQD8VST8VUj8VWz8VZD8VbT8Vdj8Vfz8VQAAqiQAqkgAqmwAqpAAqr" +
        "QAqtgAqvwAqgAkqiQkqkgkqmwkqpAkqrQkqtgkqvwkqgBIqiRIqkhIqmxIqpBIqrRIqthIqvxIqgBsqiRsqkhsqmxsqpBsqrRsqthsqvxsqgCQ" +
        "qiSQqkiQqmyQqpCQqrSQqtiQqvyQqgC0qiS0qki0qmy0qpC0qrS0qti0qvy0qgDYqiTYqkjYqmzYqpDYqrTYqtjYqvzYqgD8qiT8qkj8qmz8qp" +
        "D8qrT8qtj8qvz8qgAA/yQA/0gA/2wA/5AA/7QA/9gA//wA/wAk/yQk/0gk/2wk/5Ak/7Qk/9gk//wk/wBI/yRI/0hI/2xI/5BI/7RI/9hI//xI" +
        "/wBs/yRs/0hs/2xs/5Bs/7Rs/9hs//xs/wCQ/ySQ/0iQ/2yQ/5CQ/7SQ/9iQ//yQ/wC0/yS0/0i0/2y0/5C0/7S0/9i0//y0/wDY/yTY/0jY/2" +
        "zY/5DY/7TY/9jY//zY/wD8/yT8/0j8/2z8/5D8/7T8/9j8//z8/yH/C05FVFNDQVBFMi4wAwEAAAAh+QQEAAAfACwAAAAAUAA8AAAI6AAPCBxI" +
        "sKDBgwgTKlzIsKHDhxAjSpxIsWJCAwcxGtRYkCNBjwNBChR5gKRJiyhTqlzJsqXLlxFPbsxIc6bNjjVxwtzJs6fPn0A/5hR6k6jOo0aThgzKtK" +
        "nTp1ARykS6tGhVqiOHXo3KtavXrwqnKs1qlSzWklrNgl3Ltm1XsVvjqpWLtmzds27z6t0rEe7cv3fHBqbrl6/hw4gXFl6cdjDgwokjS17L2G7l" +
        "s5Ana9789bJgz4Qbcx5Neifox41POy7NurXp1LAtx8brurbthqpzzxZ8u7dv3LtDyx5O+7dx27qJfw4uMCAAOw=="
    }
}
