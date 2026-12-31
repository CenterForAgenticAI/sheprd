package org.sheprd.remote.ui.chat

import android.app.Application
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.sheprd.model.AppAppearance
import org.sheprd.model.Transcript
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.design.ChatAgentRow
import org.sheprd.remote.ui.design.catalog.CatalogSamples
import org.sheprd.remote.ui.theme.SheprdTheme

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w390dp-h760dp-xhdpi")
class ChatLinkMenuTests {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    @Test fun copyFromSessionLeavesHistoryAlone() {
        var copies = 0
        compose.setContent {
            SheprdTheme(appearance = AppAppearance.DARK) {
                Surface(Modifier.fillMaxSize()) {
                    SessionSettingsContent(
                        Transcript(agent = "Claude"), "Studio", null, true, false, {}, {},
                        onHistory = { error("Opened history") }, onMove = {},
                        onCopyLink = { copies++ },
                    )
                }
            }
        }
        compose.shoot("android-session")
        compose.onNodeWithText("Copy chat link").performClick()
        assertEquals(1, copies)
    }

    @Test fun menuOmitsCopyWhenTheRowHasNoLinkAction() {
        compose.setContent {
            SheprdTheme {
                ChatAgentRow(CatalogSamples.roleRows().last(), 1, 1, onClick = {}, onSummarize = {})
            }
        }
        compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick)).performTouchInput { longClick() }
        compose.onNodeWithText("Summarize").assertExists()
        compose.onNodeWithText("Copy chat link").assertDoesNotExist()
    }

    @Test fun longPressCopiesWithoutOpeningTheChat() {
        var copies = 0
        compose.setContent {
            SheprdTheme {
                ChatAgentRow(
                    CatalogSamples.roleRows().last(), 1, 1,
                    onClick = { error("Opened chat") },
                    onCopyLink = { copies++ },
                )
            }
        }
        compose.onNodeWithText("Copy chat link").assertDoesNotExist()
        compose.onNode(SemanticsMatcher.keyIsDefined(SemanticsActions.OnLongClick)).performTouchInput { longClick() }
        compose.onNodeWithText("Copy chat link").performClick()
        assertEquals(1, copies)
    }
}
