package org.sheprd.remote.ui.chat

import android.content.Context
import android.os.Build
import android.widget.Toast
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.Link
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
import org.sheprd.model.displayName
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.components.copyText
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
)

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
        devices = computer?.home?.simulators.orEmpty().filter { it.pane == key.pane },
        secrets = computer?.home?.secrets.orEmpty().filter { it.pane == key.pane },
    )
}

internal fun ChatScreenMeta.barActions(
    context: Context,
    reference: () -> String?,
    showFilter: Boolean,
    promptsOnly: Boolean,
    showLiveMachine: Boolean,
    openTerminal: (String) -> Unit,
    openDevices: () -> Unit,
    toggleMachine: () -> Unit,
    toggleFilter: () -> Unit,
): List<ChatBarAction> = buildList {
    if (item != null) {
        val copy: () -> Unit = {
            val text = reference()
            if (text == null) {
                Toast.makeText(context, "Reconnect to verify this chat before copying its link.", Toast.LENGTH_SHORT).show()
            } else if (!copyText(context, "Chat link", text)) {
                Toast.makeText(context, "Couldn’t copy chat link", Toast.LENGTH_SHORT).show()
            } else if (Build.VERSION.SDK_INT < 33) {
                Toast.makeText(context, "Chat link copied", Toast.LENGTH_SHORT).show()
            }
        }
        add(
            ChatBarAction(
                label = "Copy chat link",
                menuIcon = { Icon(Icons.Default.Link, contentDescription = null) },
                toolbarButton = {
                    IconButton(onClick = copy) { Icon(Icons.Default.Link, contentDescription = "Copy chat link") }
                },
                onClick = copy,
            ),
        )
    }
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
