package org.sheprd.remote.ui.chat

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.sheprd.model.ChatCommand
import org.sheprd.model.Choice
import org.sheprd.model.ConfigOption
import org.sheprd.model.Mode
import org.sheprd.model.Modes
import org.sheprd.model.OptionCategory
import org.sheprd.model.OptionKind
import org.sheprd.model.Transcript

class SessionSettingsLayoutTests {
    private fun select(id: String, category: OptionCategory, vararg choices: String) = ConfigOption(
        id = id,
        name = id.replaceFirstChar { it.uppercaseChar() },
        category = category,
        kind = OptionKind.Select(choices.map { Choice(it, it) }, choices.first()),
    )

    private val legacyModes = Modes(listOf(Mode("default", "Default"), Mode("plan", "Plan")), "default")

    @Test
    fun modeSettingReplacesOlderModesSoModeShowsOnce() {
        val transcript = Transcript(
            agent = "gemini",
            modes = legacyModes,
            options = listOf(
                select("mode", OptionCategory.MODE, "default", "auto"),
                select("model", OptionCategory.MODEL, "neon", "carbon"),
            ),
        )
        val layout = SessionSettingsLayout.of(transcript)

        val mode = layout.mode!!
        assertEquals(listOf("default", "auto"), mode.choices.map { it.id })
        assertEquals(ChatCommand.SetOptionChoice("mode", "auto"), mode.command("auto"))
        assertEquals(listOf("model"), layout.rows.map { it.id })
    }

    @Test
    fun olderModesShowWhenAgentHasNoModeSetting() {
        val layout = SessionSettingsLayout.of(Transcript(agent = "claude", modes = legacyModes))

        assertEquals(listOf("default", "plan"), layout.mode!!.choices.map { it.id })
        assertEquals(ChatCommand.SetMode("plan"), layout.mode!!.command("plan"))
    }

    @Test
    fun thinkingLevelLeavesTheRowsForItsOwnPicker() {
        val transcript = Transcript(
            agent = "gemini",
            options = listOf(
                select("model", OptionCategory.MODEL, "neon", "carbon"),
                select("thinking", OptionCategory.THOUGHT_LEVEL, "low", "medium", "high"),
            ),
        )
        val layout = SessionSettingsLayout.of(transcript)

        assertEquals("thinking", layout.thinking!!.option.id)
        assertEquals(listOf("model"), layout.rows.map { it.id })
        assertNull(layout.mode)
    }

    @Test
    fun singleChoiceThinkingStaysAnOrdinaryRow() {
        val transcript = Transcript(
            agent = "gemini",
            options = listOf(select("thinking", OptionCategory.THOUGHT_LEVEL, "high")),
        )
        val layout = SessionSettingsLayout.of(transcript)

        assertNull(layout.thinking)
        assertEquals(listOf("thinking"), layout.rows.map { it.id })
    }
}
