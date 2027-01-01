package org.sheprd.remote.ui.chat

import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.Smartphone
import androidx.compose.material.icons.filled.Terminal
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import org.sheprd.model.ChatItem
import org.sheprd.model.Home
import org.sheprd.model.PaneKey
import org.sheprd.model.TerminalItem
import org.sheprd.model.Transcript
import org.sheprd.model.displayName
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.design.Tokens

internal data class ChatScreenMeta(
    val item: ChatItem? = null,
    val origin: Home.ChatRow? = null,
    /** Names the chat's creator once it is closed; see [Home.unlistedCreatorOf]. */
    val unlistedCreator: String? = null,
    val terminal: TerminalItem? = null,
    val workspace: Home.Workspace? = null,
    val activeMachine: Home.Machine? = null,
    val title: String = "",
    val link: MachineLinkState? = null,
    val homeLive: Boolean = false,
    val pin: String? = null,
    val computerName: String = "",
    /** The computer's name as the session sheet shows it, told apart from same-named ones. */
    val hostName: String? = null,
    val secrets: List<Home.Secret> = emptyList(),
    val devices: List<org.sheprd.model.Simulator> = emptyList(),
    val workers: List<Home.ChatRow> = emptyList(),
) {
    /** The header counts all running activities, including chats outside the transcript. */
    fun runningActivities(transcript: Transcript?): Int =
        if (transcript == null) 0 else transcript.runningActivities + workers.count { it.workerRunning }
}

internal fun chatMeta(st: FleetUiState, key: PaneKey, fallbackTitle: String): ChatScreenMeta {
    val foundItem = st.chatItems.firstOrNull { it.key == key }
    val foundTerm = st.terminalItems.firstNotNullOfOrNull { it.forAgent(key, st.pendingFavorites) }
    val ws = foundItem?.workspace ?: foundTerm?.workspace
    val computer = st.machines.firstOrNull { it.computer.device == key.device }
    val machine = computer?.home?.liveTargetFor(key.pane, ws?.id)
    val resolvedTitle = foundItem?.chat?.title?.takeIf { it.isNotBlank() } ?: foundTerm?.title ?: fallbackTitle
    return ChatScreenMeta(
        foundItem, foundItem?.let { computer?.home?.originOf(it.chat) },
        foundItem?.let { computer?.home?.unlistedCreatorOf(it.chat) }, foundTerm, ws, machine, resolvedTitle,
        // The raw link, not presentedStatus: a stale "needs update" must
        // never hide that the computer went offline or unpaired.
        link = computer?.status.takeUnless { st.demoMode },
        homeLive = computer?.homeLive == true && computer.status == MachineLinkState.ONLINE,
        pin = computer?.computer?.fingerprint?.hex.takeUnless { st.demoMode },
        computerName = computer?.computer?.name.orEmpty(),
        hostName = st.machines.map { it.computer }.displayName(forDevice = key.device),
        workers = foundItem?.let { computer?.home?.workersOf(it.chat) }.orEmpty(),
        devices = computer?.home?.simulators.orEmpty().filter { it.pane == key.pane },
        secrets = computer?.home?.secrets.orEmpty().filter { it.pane == key.pane },
    )
}

internal fun ChatScreenMeta.barActions(
    showFilter: Boolean,
    promptsOnly: Boolean,
    showLiveMachine: Boolean,
    openTerminal: (String) -> Unit,
    openDevices: () -> Unit,
    toggleMachine: () -> Unit,
    toggleFilter: () -> Unit,
): List<ChatBarAction> = buildList {
    if (terminal != null) {
        add(
            ChatBarAction(
                label = "Open terminal",
                menuIcon = { Icon(Icons.Default.Terminal, contentDescription = null) },
                toolbarButton = {
                    IconButton(onClick = { openTerminal(terminal.title) }) {
                        Icon(Icons.Default.Terminal, contentDescription = "Open terminal")
                    }
                },
                onClick = { openTerminal(terminal.title) },
            ),
        )
    }
    if (devices.isNotEmpty()) {
        val count = devices.size
        add(
            ChatBarAction(
                label = "Devices ($count)",
                menuIcon = { DeviceCount(count) },
                toolbarButton = {
                    IconButton(onClick = openDevices) {
                        DeviceCount(count)
                    }
                },
                onClick = openDevices,
            ),
        )
    }
    if (activeMachine != null) {
        add(
            ChatBarAction(
                label = if (showLiveMachine) "Hide ${activeMachine.name}" else "Show ${activeMachine.name}",
                menuIcon = {
                    Icon(
                        if (activeMachine.isAndroid) Icons.Default.Smartphone else Icons.Default.Computer,
                        contentDescription = null,
                    )
                },
                toolbarButton = {
                    LiveMachineToolbarAction(
                        machine = activeMachine,
                        active = showLiveMachine,
                        onClick = toggleMachine,
                    )
                },
                onClick = toggleMachine,
            ),
        )
    }
    if (showFilter) {
        add(
            ChatBarAction(
                label = if (promptsOnly) "Show all messages" else "Prompts only",
                menuIcon = {
                    Icon(
                        Icons.Default.FilterList,
                        contentDescription = null,
                        tint = if (promptsOnly) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                },
                toolbarButton = {
                    IconButton(onClick = toggleFilter) {
                        Icon(
                            Icons.Default.FilterList,
                            contentDescription = "Prompts only",
                            tint = if (promptsOnly) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                },
                onClick = toggleFilter,
            ),
        )
    }
}

/** Names a creator no listed chat is, so there is nothing to open. */
@Composable
internal fun UnlistedCreator(name: String) {
    Text(
        "Created by · $name",
        Modifier.padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.m),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        style = MaterialTheme.typography.labelLarge,
    )
}
