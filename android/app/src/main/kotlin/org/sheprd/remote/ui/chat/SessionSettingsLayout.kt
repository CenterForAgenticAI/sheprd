package org.sheprd.remote.ui.chat

import org.sheprd.model.ChatCommand
import org.sheprd.model.ConfigOption
import org.sheprd.model.OptionCategory
import org.sheprd.model.OptionKind
import org.sheprd.model.Transcript

/** One mode the chat can switch to, from the agent's mode setting or its older mode list. */
internal data class ModeChoice(val id: String, val name: String, val description: String?)

/** The chat's modes, and the command that picks one. */
internal data class ModePicker(
    val choices: List<ModeChoice>,
    val current: String,
    val command: (String) -> ChatCommand,
)

/**
 * Where each of a chat's settings goes in the session sheet. The agent's mode
 * setting wins over its older mode list, as on the desktop, so the sheet never
 * shows two Mode sections.
 */
internal data class SessionSettingsLayout(
    val mode: ModePicker?,
    val rows: List<ConfigOption>,
) {
    companion object {
        fun of(transcript: Transcript): SessionSettingsLayout {
            val modeOption = transcript.options.firstOrNull {
                it.category == OptionCategory.MODE && it.kind is OptionKind.Select
            }
            val mode = modeOption?.let { option ->
                val kind = option.kind as OptionKind.Select
                ModePicker(
                    choices = kind.choices.map { ModeChoice(it.id, it.name, it.description) },
                    current = kind.current,
                    command = { ChatCommand.SetOptionChoice(option.id, it) },
                )
            } ?: transcript.modes?.takeIf { it.available.isNotEmpty() }?.let { modes ->
                ModePicker(
                    choices = modes.available.map { ModeChoice(it.id, it.name, it.description) },
                    current = modes.current,
                    command = { ChatCommand.SetMode(it) },
                )
            }
            val rows = transcript.options.filter { it !== modeOption }
            return SessionSettingsLayout(mode, rows)
        }
    }
}
