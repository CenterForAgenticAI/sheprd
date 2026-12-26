package org.sheprd.remote.ui.chat

import android.app.Application
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material3.Text
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.click
import androidx.compose.ui.test.onNodeWithText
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

    @Test fun foldsAwayWithItsLastWordsAndTakesNoTouches() {
        var value by mutableStateOf<String?>("Open a PR")
        var taps = 0
        compose.setContent { ComposerReveal(value) { Text(it, Modifier.clickable { taps++ }) } }
        compose.onNodeWithText("Open a PR").performTouchInput { click() }
        compose.runOnIdle { assertEquals(1, taps) }

        compose.mainClock.autoAdvance = false
        compose.runOnUiThread { value = null }
        repeat(4) { compose.mainClock.advanceTimeByFrame() }
        compose.onNodeWithText("Open a PR").assertExists().performTouchInput { click() }
        assertEquals(1, taps)

        compose.mainClock.autoAdvance = true
        compose.waitForIdle()
        compose.onNodeWithText("Open a PR").assertDoesNotExist()
        value = "Commit"
        compose.onNodeWithText("Commit").assertExists()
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
