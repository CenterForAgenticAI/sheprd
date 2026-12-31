package org.sheprd.model

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put

/**
 * A settings page an agent may open (`control::phone::SettingsPage`), by
 * its stable wire name. Pages iOS nests under another open that one here,
 * where Android shows them in place.
 */
enum class AgentSettingsPage(val wire: String) {
    CHATS("chats"),
    COMPUTERS("computers"),
    DELIVERY("delivery"),
    DESK_HOLD("desk-hold"),
    FLEET("fleet"),
    GITHUB("github"),
    NOTIFICATIONS("notifications"),
    PRIVACY("privacy"),
    PROVIDERS("providers"),
    RELAYS("relays"),
    SOUNDS("sounds"),
    TERMINAL_KEYS("terminal-keys"),
    TEXT_SHORTCUTS("text-shortcuts"),
    VOICE("voice"),
    ;

    companion object {
        fun parse(wire: String?): AgentSettingsPage? = entries.firstOrNull { it.wire == wire }
    }
}

/** A settings row an agent may highlight (`control::phone::Highlight`), and the page it is on. */
enum class AgentHighlight(val wire: String, val page: AgentSettingsPage) {
    CHAT_ROWS("chat-rows", AgentSettingsPage.CHATS),
    FACE_ID("face-id", AgentSettingsPage.PRIVACY),
    HAPTICS("haptics", AgentSettingsPage.SOUNDS),
    LIVE_ACTIVITIES("live-activities", AgentSettingsPage.NOTIFICATIONS),
    PUSH_RELAY("push-relay", AgentSettingsPage.NOTIFICATIONS),
    SOUNDS("sounds", AgentSettingsPage.SOUNDS),
    SPEAK_RESULTS("speak-results", AgentSettingsPage.VOICE),
    STORAGE("storage", AgentSettingsPage.PRIVACY),
    TEST_PUSH("test-push", AgentSettingsPage.NOTIFICATIONS),
    VOICE_CONFIRMATION("voice-confirmation", AgentSettingsPage.VOICE),
    VOICE_LANGUAGE("voice-language", AgentSettingsPage.VOICE),
    ;

    companion object {
        fun parse(wire: String?): AgentHighlight? = entries.firstOrNull { it.wire == wire }
    }
}

/** A screen of the app as `control::phone::Screen` names it on the wire. */
sealed class AgentScreen {
    data object Home : AgentScreen()
    data object Workspaces : AgentScreen()
    data object PullRequests : AgentScreen()
    data object Settings : AgentScreen()
    data class SettingsPage(val page: AgentSettingsPage) : AgentScreen()
    data object NewWorkspace : AgentScreen()
    data class Chat(val pane: String) : AgentScreen()
    data class Term(val pane: String) : AgentScreen()
    data class Workspace(val workspace: String) : AgentScreen()
    data class Changes(val workspace: String) : AgentScreen()
    data class Computer(val computer: String) : AgentScreen()

    fun toJson(): JsonObject = buildJsonObject {
        when (this@AgentScreen) {
            Home -> put("screen", "home")
            Workspaces -> put("screen", "workspaces")
            PullRequests -> put("screen", "pull_requests")
            Settings -> put("screen", "settings")
            is SettingsPage -> { put("screen", "settings_page"); put("page", page.wire) }
            NewWorkspace -> put("screen", "new_workspace")
            is Chat -> { put("screen", "chat"); put("pane", pane) }
            is Term -> { put("screen", "term"); put("pane", pane) }
            is Workspace -> { put("screen", "workspace"); put("workspace", workspace) }
            is Changes -> { put("screen", "changes"); put("workspace", workspace) }
            is Computer -> { put("screen", "computer"); put("computer", computer) }
        }
    }

    companion object {
        /** The screen [json] names, or null for one this app does not know or with an empty id. */
        fun parse(json: JsonObject?): AgentScreen? {
            json ?: return null
            fun text(key: String) = (json[key] as? JsonPrimitive)?.contentOrNull?.takeIf { it.isNotEmpty() }
            return when (text("screen")) {
                "home" -> Home
                "workspaces" -> Workspaces
                "pull_requests" -> PullRequests
                "settings" -> Settings
                "settings_page" -> AgentSettingsPage.parse(text("page"))?.let(::SettingsPage)
                "new_workspace" -> NewWorkspace
                "chat" -> text("pane")?.let(::Chat)
                "term" -> text("pane")?.let(::Term)
                "workspace" -> text("workspace")?.let(::Workspace)
                "changes" -> text("workspace")?.let(::Changes)
                "computer" -> text("computer")?.let(::Computer)
                else -> null
            }
        }
    }
}

/** Where a computer's [AgentScreen] of a chat, terminal, or workspace leads in this app. */
sealed class AgentRoute {
    data class Chat(val key: PaneKey, val title: String, val expectedThread: String? = null) : AgentRoute()
    data class Term(val key: PaneKey, val title: String) : AgentRoute()
    data class Workspace(val key: WorkspaceKey) : AgentRoute()
    data class Changes(val key: WorkspaceKey) : AgentRoute()

    companion object {
        /**
         * The route [screen] names on computer [device], whose home is
         * [home]; null for a tab or form, or a pane or workspace it does
         * not list. A chat that is a terminal agent this app does not show
         * as a chat opens in its terminal, as iOS does.
         */
        fun of(screen: AgentScreen, device: String, home: org.sheprd.model.Home?): AgentRoute? {
            val workspaces = home?.workspaces.orEmpty()
            return when (screen) {
                is AgentScreen.Chat -> chat(screen.pane, device, workspaces) ?: term(screen.pane, device, workspaces)
                is AgentScreen.Term -> term(screen.pane, device, workspaces)
                is AgentScreen.Workspace -> workspaces.firstOrNull { it.id == screen.workspace }
                    ?.let { Workspace(WorkspaceKey(device, it.id)) }
                is AgentScreen.Changes -> workspaces.firstOrNull { it.id == screen.workspace }
                    ?.let { Changes(WorkspaceKey(device, it.id)) }
                else -> null
            }
        }

        private fun chat(pane: String, device: String, workspaces: List<org.sheprd.model.Home.Workspace>): AgentRoute? {
            workspaces.flatMap { it.chats }.firstOrNull { paneNamed(it.pane, pane) }
                ?.let { return Chat(PaneKey(device, it.pane), it.title) }
            for (terminal in workspaces.flatMap { it.terminals }) {
                val listed = terminal.panes.firstOrNull { paneNamed(it.pane, pane) } ?: continue
                val agent = terminal.agentFor(listed.pane)
                if (agent?.opensAsChat == true) {
                    return Chat(PaneKey(device, listed.pane), agent.title?.takeIf { it.isNotBlank() } ?: terminal.label)
                }
            }
            return null
        }

        private fun term(pane: String, device: String, workspaces: List<org.sheprd.model.Home.Workspace>): AgentRoute? {
            for (terminal in workspaces.flatMap { it.terminals }) {
                val listed = terminal.panes.firstOrNull { paneNamed(it.pane, pane) } ?: continue
                return Term(PaneKey(device, listed.pane), terminal.label)
            }
            return null
        }

        private val bareTerminal = Regex("t[0-9A-Za-z]+")
        private val tmuxTerminal = Regex("tmux-[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}")

        /**
         * Whether [listed], a pane id as the phone lists it, is the pane
         * [named] an agent wrote: the same id, or, for a herdr-core terminal
         * the desktop calls `core:ADDRESS`, the phone's `core:TAG-HEX`, its
         * boot's 8-hex-digit tag then the address's bytes in hex
         * (`control::favorites::core_pane`).
         */
        fun paneNamed(listed: String, named: String): Boolean {
            if (listed == named) return true
            val prefix = "core:"
            // Desktop uses core: for tmux tabs too; the phone names the backend.
            if (listed.startsWith("tmux:") && named.startsWith(prefix)) {
                val address = named.removePrefix(prefix)
                return tmuxTerminal.matches(address) && listed == "tmux:$address"
            }
            if (!listed.startsWith(prefix)) return false
            // Older links use a bare core terminal address (t7), not core:t7.
            if (!named.startsWith(prefix) && !bareTerminal.matches(named)) return false
            val address = named.removePrefix(prefix)
            if (address.isEmpty() || '-' in address) return false
            val rest = listed.removePrefix(prefix)
            val dash = rest.indexOf('-')
            if (dash != 8 || !rest.take(8).all { it.isDigit() || it.lowercaseChar() in 'a'..'f' }) return false
            val hex = address.toByteArray(Charsets.UTF_8).joinToString("") { "%02x".format(it) }
            return rest.substring(dash + 1) == hex
        }
    }
}
