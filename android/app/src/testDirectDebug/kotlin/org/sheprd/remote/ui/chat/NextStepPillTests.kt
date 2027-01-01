package org.sheprd.remote.ui.chat

import android.app.Application
import androidx.compose.foundation.layout.padding
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.click
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.sheprd.model.NextStep
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared

@RunWith(RobolectricTestRunner::class)
@Config(application = Application::class, sdk = [35], qualifiers = "w320dp-h640dp-xhdpi")
class NextStepPillTests {
    private val compose = composeRule()
    @get:Rule val rules = compose.declared()

    @Test fun editAndDismissNeverSendContinue() {
        val actions = mutableListOf<String>()
        compose.setContent {
            NextStepPill(
                NextStep.CONTINUING,
                onSend = { actions += "send" },
                onEdit = { actions += "draft suggestion" },
                onDismiss = { actions += "dismiss" },
                onEditPrompt = { actions += "edit" },
                modifier = Modifier.padding(horizontal = 12.dp),
            )
        }
        compose.onNodeWithText("Edit prompt").assertIsDisplayed().performTouchInput { click() }
        compose.onNodeWithContentDescription("Keep stopped").assertIsDisplayed().performTouchInput { click() }
        compose.runOnIdle { assertEquals(listOf("edit", "dismiss"), actions) }
        compose.onNodeWithText("Continue").assertIsDisplayed().performTouchInput { click() }
        compose.runOnIdle { assertEquals(listOf("edit", "dismiss", "send"), actions) }
    }
}
