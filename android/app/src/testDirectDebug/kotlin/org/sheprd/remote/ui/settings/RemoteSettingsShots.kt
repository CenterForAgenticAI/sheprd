package org.sheprd.remote.ui.settings

import android.app.Application
import androidx.compose.material3.Surface
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import kotlinx.serialization.json.JsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import org.sheprd.model.AppAppearance
import org.sheprd.remote.net.HostSettings
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.ui.chat.component.composeRule
import org.sheprd.remote.ui.chat.component.declared
import org.sheprd.remote.ui.chat.component.shoot
import org.sheprd.remote.ui.theme.SheprdTheme
import org.sheprd.remote.ui.workspaces.ComputerSelectField
import org.sheprd.remote.ui.workspaces.ComputerSelectOption

@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(application = Application::class, sdk = [35], qualifiers = "w360dp-h720dp-xhdpi")
class RemoteSettingsShots {
    private val compose = composeRule()

    @get:Rule
    val rules = compose.declared()

    private fun snapshot(revision: String, wrap: Boolean) = HostSettings(
        "Linux", revision, listOf(
            HostSettings.Field("chat.layout", "Chat layout", "Chat", "Layout", JsonPrimitive("timeline"),
                listOf(HostSettings.Choice("Timeline", JsonPrimitive("timeline")))),
            HostSettings.Field("chat.glide", "Smooth chat scrolling", "Chat", "Layout", JsonPrimitive(false), emptyList()),
            HostSettings.Field("chat.wrap_code", "Wrap code", "Chat", "Code blocks", JsonPrimitive(wrap), emptyList()),
            HostSettings.Field("chat.code_line_numbers", "Number code lines", "Chat", "Code blocks", JsonPrimitive(false), emptyList()),
            HostSettings.Field("chat.code_stripes", "Alternate line colors", "Chat", "Code blocks", JsonPrimitive(false), emptyList()),
        ),
    )

    @Test
    fun saveThenConflictRequiresReload() {
        val editor = HostSettingsEditor()
        editor.finish(requireNotNull(editor.begin(null)), Result.success(snapshot("a", false)))
        val edits = mutableListOf<HostSettings.Edit?>()
        fun request(edit: HostSettings.Edit?) {
            edits.add(edit)
            val ticket = requireNotNull(editor.begin(edit))
            val response = when (edit?.revision) {
                "a" -> Result.success(snapshot("b", true))
                null -> Result.success(snapshot("c", true))
                else -> Result.failure(RemoteStatusException(409, "conflict"))
            }
            editor.finish(ticket, response)
        }
        compose.setContent {
            SheprdTheme(appearance = AppAppearance.DARK) {
                Surface {
                    RemoteSettingsPage("Chat", editor, true, {}, {}, ::request) {
                        ComputerSelectField(listOf(ComputerSelectOption("id", "Forge", editor.subtitle())), "id", {})
                    }
                }
            }
        }
        compose.shoot("before")
        compose.onNodeWithText("Wrap code").performClick()
        compose.onNodeWithText("All changes saved").assertExists()
        compose.shoot("after")
        compose.onNodeWithText("Wrap code").performClick()
        compose.onNodeWithText("Retry save").assertDoesNotExist()
        compose.onNodeWithText("Reload").assertExists()
        compose.shoot("conflict")
        compose.onNodeWithText("Reload").performClick()
        compose.waitForIdle()
        assertEquals(
            listOf(
                HostSettings.Edit("chat.wrap_code", JsonPrimitive(true), "a"),
                HostSettings.Edit("chat.wrap_code", JsonPrimitive(false), "b"),
                null,
            ),
            edits,
        )
        assertEquals("c", editor.snapshot?.revision)
    }
}
