package org.sheprd.remote.ui.chat

import android.app.Application
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTouchInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.sheprd.model.AppAppearance
import org.sheprd.model.ChatCommand
import org.sheprd.model.Choice
import org.sheprd.model.ConfigOption
import org.sheprd.model.DemoChatCredit
import org.sheprd.model.OptionCategory
import org.sheprd.model.OptionKind
import org.sheprd.model.Transcript
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.design.ComposerAction
import org.sheprd.remote.ui.design.ComposerBar
import org.sheprd.remote.ui.design.ComposerButton
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.theme.SheprdTheme

/**
 * The plan credit around the composer and in the session settings, as the
 * desktop's fixture describes it; with `-Psheprd.shots=DIR` it also leaves
 * pictures there, dark and light.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h720dp-xhdpi")
class ChatCreditShots {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    private val credit = DemoChatCredit.sample

    private val transcript = Transcript(
        agent = "Claude",
        options = listOf(
            ConfigOption(
                "model", "Model", OptionCategory.MODEL,
                kind = OptionKind.Select(listOf(Choice("opus", "Opus"), Choice("sonnet", "Sonnet"), Choice("haiku", "Haiku")), "opus"),
            ),
            ConfigOption(
                "effort", "Thinking", OptionCategory.THOUGHT_LEVEL,
                kind = OptionKind.Select(listOf(Choice("low", "Low"), Choice("high", "High"), Choice("max", "Max")), "high"),
            ),
        ),
    )

    private fun draw(appearance: AppAppearance, content: @Composable () -> Unit) {
        compose.setContent {
            SheprdTheme(appearance = appearance) {
                Column(
                    Modifier.background(MaterialTheme.colorScheme.background).fillMaxWidth().padding(Tokens.Space.l),
                    verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs),
                ) { content() }
            }
        }
    }

    @Composable
    private fun Foot(onUse: () -> Unit = {}) {
        credit.suggestion?.let { ChatCreditSuggestion(it, onUse = onUse) }
        ComposerBar(
            "Rename the helper and fix its call sites",
            {},
            "Message Claude",
            action = ComposerAction.SEND,
            onAction = {},
            attach = { ComposerButton(Icons.Rounded.Add, "Attach", onClick = {}) },
        )
        ChatCreditLine(credit)
    }

    @Test
    fun `pressing and dragging reads each hour then restores the day total`() {
        draw(AppAppearance.DARK) { ChatCreditLine(credit) }
        val bars = compose.onNodeWithTag("credit-hours", useUnmergedTree = true)
        val day = credit.displayDay!!
        fun expectLabel(index: Int?) {
            val label = if (index == null) "24h 50% · 11% chat · 1d 4h left" else day.label(index)
            val text = compose.onNodeWithText(label, useUnmergedTree = true).fetchSemanticsNode().boundsInRoot
            val chart = bars.fetchSemanticsNode().boundsInRoot
            assertTrue(text.left >= chart.right)
            assertTrue(text.center.y in chart.top..chart.bottom)
        }
        expectLabel(null)
        bars.performTouchInput { down(centerRight) }
        expectLabel(23)
        bars.performTouchInput { moveTo(centerLeft) }
        expectLabel(0)
        bars.performTouchInput { up() }
        expectLabel(null)
    }

    @Test
    @Config(qualifiers = "w320dp-h640dp-xhdpi")
    fun `a narrow footer drops a long chat amount before the warning`() {
        val long = credit.copy(chat = credit.chat!!.copy(amount = "123,456,789.00 tok"))
        draw(AppAppearance.DARK) { ChatCreditLine(long) }
        compose.onNodeWithText("24h 50% · 1d 4h left", useUnmergedTree = true).assertExists()
        compose.onNodeWithContentDescription(long.hint).assertExists()
    }

    @Test
    fun `the suggestion switches only when Use is tapped`() {
        var used = 0
        draw(AppAppearance.DARK) { Foot(onUse = { used++ }) }
        compose.onNodeWithText("Light task: Sonnet would likely do, at ~0.4× the credit.").assertExists()
        compose.onNodeWithContentDescription(credit.hint).assertExists()
        assertEquals(0, used)
        compose.onNodeWithText("Use Sonnet").performClick()
        assertEquals(1, used)
    }

    @Test
    fun `the settings show a factor beside every other choice`() {
        val sent = ArrayList<ChatCommand>()
        draw(AppAppearance.DARK) { SessionSettingsContent(transcript, null, null, false, false, {}, { sent += it }, credit = credit) }
        // Closed rows show only their current choice.
        compose.onNodeWithText("High").assertExists()
        compose.onAllNodesWithContentDescription("times the credit", substring = true).assertCountEquals(0)
        // Thinking: Low and Max have factors, High is current.
        compose.onNodeWithText("Thinking").performClick()
        compose.onNodeWithContentDescription("about 0.6 times the credit").assertExists()
        compose.onNodeWithContentDescription("about 1.7 times the credit").assertExists()
        compose.onNodeWithText("Model").performClick()
        compose.onNodeWithContentDescription("about 0.4 times the credit").assertExists()
        compose.onNodeWithContentDescription("about 0.03 times the credit").assertExists()
        compose.onAllNodesWithContentDescription("times the credit", substring = true).assertCountEquals(2)
        compose.onNodeWithText("Sonnet").performClick()
        compose.onNodeWithText("Thinking").performClick()
        compose.onNodeWithText("Max").performClick()
        compose.onAllNodesWithContentDescription("times the credit", substring = true).assertCountEquals(0)
        assertEquals(
            listOf<ChatCommand>(ChatCommand.SetOptionChoice("model", "sonnet"), ChatCommand.SetOptionChoice("effort", "max")),
            sent,
        )
    }

    @Test
    fun shots() {
        var appearance by mutableStateOf(AppAppearance.DARK)
        var settings by mutableStateOf(false)
        compose.setContent {
            SheprdTheme(appearance = appearance) {
                Column(
                    Modifier.background(MaterialTheme.colorScheme.background).fillMaxWidth().padding(Tokens.Space.l),
                    verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs),
                ) {
                    if (settings) SessionSettingsContent(transcript, null, null, false, false, {}, {}, credit = credit) else Foot()
                }
            }
        }
        for (shown in listOf(AppAppearance.DARK, AppAppearance.LIGHT)) {
            appearance = shown
            settings = false
            compose.shoot("credit-composer-${shown.name.lowercase()}")
            settings = true
            compose.waitForIdle()
            compose.onNodeWithText("Model").performClick()
            compose.shoot("credit-settings-${shown.name.lowercase()}")
            compose.onNodeWithText("Thinking").performClick()
            compose.shoot("thinking-settings-${shown.name.lowercase()}")
        }
    }
}
