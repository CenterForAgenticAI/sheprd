package org.sheprd.remote.ui.chat

import android.app.Application
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35])
class ComposerRevealTests {
    private val compose = composeRule()
    @get:Rule val rules = compose.declared()

    @Test fun takesNoTouchesOrAccessibilityActionsWhileFoldingAway() {
        var value by mutableStateOf<String?>("Open a PR")
        var taps = 0
        var shown = false
        compose.setContent {
            ComposerReveal(value) {
                shown = true
                DisposableEffect(Unit) { onDispose { shown = false } }
                Text(it, Modifier.height(200.dp).clickable { taps++ })
            }
        }
        compose.onNodeWithText("Open a PR").performTouchInput { click() }
        compose.runOnIdle { assertEquals(1, taps) }

        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { value = null }
        repeat(4) {
            // The change reaches the composition through the main thread.
            compose.waitForIdle()
            compose.mainClock.advanceTimeByFrame()
        }
        assertTrue(shown)
        compose.onNodeWithText("Open a PR").assertDoesNotExist()
        compose.onAllNodes(hasClickAction()).assertCountEquals(0)
        compose.onRoot().performTouchInput { click(Offset(5f, 5f)) }
        assertEquals(1, taps)

        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        assertFalse(shown)
        value = "Commit"
        compose.onNodeWithText("Commit").performClick()
        compose.runOnIdle { assertEquals(2, taps) }
    }

    private fun list(start: Int): Pair<LazyListState, (Int) -> Unit> {
        val state = LazyListState(start)
        var height by mutableStateOf(300)
        compose.setContent {
            LazyColumn(Modifier.height(height.dp).keepsEnd(state), state) {
                items(20) { Text("Row $it", Modifier.fillMaxWidth().height(50.dp)) }
            }
        }
        compose.waitForIdle()
        return state to { height = it; compose.waitForIdle() }
    }

    @Test fun aShorterListKeepsItsEndInView() {
        val (state, resize) = list(start = 19)
        assertFalse(state.canScrollForward)
        for (height in listOf(290, 230, 120)) {
            resize(height)
            assertFalse(state.canScrollForward)
            assertEquals(19, state.layoutInfo.visibleItemsInfo.last().index)
        }
        resize(300)
        assertFalse(state.canScrollForward)
    }

    @Test fun aListReadFurtherUpStaysInPlace() {
        val (state, resize) = list(start = 4)
        resize(120)
        assertEquals(4, state.firstVisibleItemIndex)
        assertEquals(0, state.firstVisibleItemScrollOffset)
        assertTrue(state.canScrollForward)
    }
}
