package org.sheprd.remote.ui.home

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material.icons.filled.DoneAll
import androidx.compose.material.icons.filled.GraphicEq
import androidx.compose.material.icons.filled.MarkChatUnread
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Sort
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.launch
import org.sheprd.model.AgentSort
import org.sheprd.model.ChatCommand
import org.sheprd.model.HomeRow
import org.sheprd.model.PaneKey
import org.sheprd.model.RowLines
import org.sheprd.model.RowText
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.components.AnswerCard
import org.sheprd.remote.ui.components.ChatAgentRow
import org.sheprd.remote.ui.components.TerminalAgentRow
import org.sheprd.remote.ui.theme.SheprdColors

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(
    fleet: FleetController,
    activity: FragmentActivity?,
    onOpenChat: (PaneKey, String) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenPair: () -> Unit,
    onOpenVoice: () -> Unit,
    onNewWorkspace: () -> Unit,
) {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val nearbyComputers by fleet.nearby.computers.collectAsState()
    val scope = rememberCoroutineScope()

    var query by remember { mutableStateOf("") }
    var searching by remember { mutableStateOf(false) }
    var selectedDevice by remember { mutableStateOf<String?>(null) }
    var showSortMenu by remember { mutableStateOf(false) }

    val filteredChats = remember(state.chatItems, selectedDevice, settings.unreadOnly, query) {
        state.chatItems.filter { item ->
            (selectedDevice == null || item.computer.device == selectedDevice) &&
                (!settings.unreadOnly || item.unread) &&
                (query.isBlank() ||
                    query.trim().lowercase().let { q ->
                        q in item.chat.title.lowercase() ||
                            q in item.workspace.label.lowercase() ||
                            q in item.computer.name.lowercase() ||
                            q in (item.chat.summary?.lastText.orEmpty().lowercase())
                    })
        }
    }
    val filteredAgents = remember(state.agentTerminals, selectedDevice, settings.unreadOnly, query) {
        state.agentTerminals.filter { item ->
            (selectedDevice == null || item.computer.device == selectedDevice) &&
                (!settings.unreadOnly || item.unread) &&
                (query.isBlank() ||
                    query.trim().lowercase().let { q ->
                        q in item.title.lowercase() ||
                            q in item.workspace.label.lowercase() ||
                            q in item.computer.name.lowercase() ||
                            q in (item.agent?.preview.orEmpty().lowercase())
                    })
        }
    }

    val sections = remember(settings.agentSort, filteredChats, filteredAgents) {
        AgentSort.organize(settings.agentSort, filteredChats, filteredAgents)
    }

    val unreadCount = remember(state.chatItems, state.agentTerminals) {
        state.chatItems.count { it.unread } + state.agentTerminals.count { it.unread }
    }

    Column(modifier = Modifier.fillMaxSize()) {
        TopAppBar(
            title = {
                if (searching) {
                    OutlinedTextField(
                        value = query,
                        onValueChange = { query = it },
                        placeholder = { Text("Search chats, workspaces…") },
                        singleLine = true,
                        modifier = Modifier.fillMaxWidth(),
                        trailingIcon = {
                            IconButton(onClick = { query = ""; searching = false }) {
                                Icon(Icons.Default.Close, contentDescription = "Close search")
                            }
                        },
                    )
                } else {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text("Sheprd", fontWeight = FontWeight.SemiBold)
                        if (state.demoMode) {
                            Surface(color = MaterialTheme.colorScheme.tertiaryContainer, shape = MaterialTheme.shapes.small) {
                                Text(
                                    "Demo",
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onTertiaryContainer,
                                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                                )
                            }
                        }
                    }
                }
            },
            actions = {
                if (state.hasComputers && !searching) {
                    IconButton(onClick = { searching = true }) {
                        Icon(Icons.Default.Search, contentDescription = "Search")
                    }
                    Box {
                        IconButton(onClick = { showSortMenu = true }) {
                            Icon(Icons.Default.Sort, contentDescription = "Sort")
                        }
                        DropdownMenu(expanded = showSortMenu, onDismissRequest = { showSortMenu = false }) {
                            AgentSort.entries.forEach { sort ->
                                DropdownMenuItem(
                                    text = { Text(sort.label, fontWeight = if (sort == settings.agentSort) FontWeight.Bold else null) },
                                    onClick = {
                                        showSortMenu = false
                                        scope.launch { fleet.repository.updateSettings { it.copy(agentSort = sort) } }
                                    },
                                )
                            }
                        }
                    }
                    IconButton(onClick = onOpenVoice) {
                        Icon(Icons.Default.GraphicEq, contentDescription = "Talk to Sheprd")
                    }
                    IconButton(onClick = onNewWorkspace) {
                        Icon(Icons.Default.Add, contentDescription = "New Workspace")
                    }
                } else if (!state.hasComputers) {
                    IconButton(onClick = onOpenPair) {
                        Icon(Icons.Default.QrCodeScanner, contentDescription = "Pair computer")
                    }
                }
            },
        )

        if (!state.hasComputers) {
            EmptyOnboardingView(
                nearbyCount = nearbyComputers.count { it.pairing },
                onPair = onOpenPair,
                onExploreDemo = { fleet.startDemo() },
            )
            return
        }

        // Filter chip bar (Material 3 expressive Android pattern)
        LazyRow(
            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 2.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (state.demoMode) {
                item {
                    FilterChip(
                        selected = true,
                        onClick = onOpenPair,
                        label = { Text("Pair real computer") },
                        leadingIcon = { Icon(Icons.Default.QrCodeScanner, contentDescription = null, modifier = Modifier.size(16.dp)) },
                    )
                }
            }
            if (unreadCount > 0 || settings.unreadOnly) {
                item {
                    FilterChip(
                        selected = settings.unreadOnly,
                        onClick = {
                            scope.launch { fleet.repository.updateSettings { it.copy(unreadOnly = !it.unreadOnly) } }
                        },
                        label = { Text(if (unreadCount > 0) "Unread ($unreadCount)" else "Unread") },
                        leadingIcon = { Icon(Icons.Default.MarkChatUnread, contentDescription = null, modifier = Modifier.size(16.dp)) },
                    )
                }
            }
            if (state.machines.size > 1) {
                item {
                    FilterChip(
                        selected = selectedDevice == null,
                        onClick = { selectedDevice = null },
                        label = { Text("All hosts") },
                    )
                }
                items(state.machines, key = { it.computer.device }) { m ->
                    FilterChip(
                        selected = selectedDevice == m.computer.device,
                        onClick = { selectedDevice = if (selectedDevice == m.computer.device) null else m.computer.device },
                        label = { Text(m.computer.name) },
                    )
                }
            }
            item {
                FilterChip(
                    selected = false,
                    onClick = { fleet.refreshAll() },
                    label = { Text("Refresh") },
                    leadingIcon = { Icon(Icons.Default.Refresh, contentDescription = null, modifier = Modifier.size(16.dp)) },
                )
            }
        }

        if (nearbyComputers.any { it.pairing }) {
            Surface(
                color = MaterialTheme.colorScheme.primaryContainer,
                shape = MaterialTheme.shapes.medium,
                modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 4.dp).clickable(onClick = onOpenPair),
            ) {
                Row(
                    modifier = Modifier.padding(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text("Computer nearby ready to pair", style = MaterialTheme.typography.titleSmall)
                        Text(nearbyComputers.first { it.pairing }.name, style = MaterialTheme.typography.bodySmall)
                    }
                    TextButton(onClick = onOpenPair) { Text("Pair") }
                }
            }
        }

        val placeVisibility = RowText.placeVisibility(
            sort = settings.agentSort,
            machineCount = state.machines.size,
            filteredByDevice = selectedDevice != null,
        )

        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (sections.isEmpty()) {
                item {
                    Box(
                        modifier = Modifier.fillMaxWidth().padding(vertical = 48.dp),
                        contentAlignment = Alignment.Center,
                    ) {
                        Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text("No chats yet", style = MaterialTheme.typography.titleMedium)
                            Text(
                                "Chats and terminal agents running in Sheprd on your computers appear here.",
                                style = MaterialTheme.typography.bodyMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            FilledTonalButton(onClick = onNewWorkspace) {
                                Icon(Icons.Default.Add, contentDescription = null)
                                Spacer(Modifier.width(6.dp))
                                Text("New Workspace")
                            }
                        }
                    }
                }
            } else {
                sections.forEach { section ->
                    item(key = "header:${section.id}") {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(top = 4.dp, bottom = 0.dp, start = 4.dp, end = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = section.title,
                                style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold),
                                color = if (section.id == "needs_you") SheprdColors.StatusBlocked else MaterialTheme.colorScheme.primary,
                            )
                            if (section.id == "needs_you" && unreadCount > 0) {
                                TextButton(onClick = {
                                    state.chatItems.filter { it.unread }.groupBy { it.computer.device }.forEach { (dev, list) ->
                                        fleet.setRead(dev, list.map { it.chat.pane }, true)
                                    }
                                }) {
                                    Icon(Icons.Default.DoneAll, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text("Mark read")
                                }
                            }
                        }
                    }

                    items(section.items, key = { it.id }) { row ->
                        when (row) {
                            is HomeRow.Chat -> {
                                val question = row.item.question
                                if (question != null) {
                                    AnswerCard(
                                        item = row.item,
                                        question = question,
                                        activity = activity,
                                        onOpenChat = { onOpenChat(row.item.key, row.item.chat.title) },
                                        onAnswer = { opt ->
                                            fleet.sendChatCommand(row.item.key, ChatCommand.Answer(question.id, opt.id))
                                        },
                                        onAnswerQuestion = { answers ->
                                            fleet.sendChatCommand(row.item.key, ChatCommand.AnswerQuestion(question.id, answers))
                                        },
                                        showsComputer = placeVisibility.showsComputer,
                                    )
                                } else {
                                    ChatAgentRow(
                                        item = row.item,
                                        titleLines = RowLines.clamp(settings.titleLines),
                                        detailLines = RowLines.clamp(settings.detailLines),
                                        showsComputer = placeVisibility.showsComputer,
                                        showsWorkspace = placeVisibility.showsWorkspace,
                                        showsPullRequest = true,
                                        onClick = { onOpenChat(row.item.key, row.item.chat.title) },
                                        onToggleFavorite = { fleet.setFavorite(row.item.key, !row.item.favorite) },
                                        onSummarize = { fleet.summarizeChat(row.item.key) },
                                        onMarkRead = { fleet.setRead(row.item.computer.device, listOf(row.item.chat.pane), true) },
                                        onOpenWorkspace = { onOpenWorkspace(WorkspaceKey(row.item.computer.device, row.item.workspace.id)) },
                                    )
                                }
                            }

                            is HomeRow.AgentTerminal -> {
                                val favPane = row.item.agent?.pane
                                TerminalAgentRow(
                                    item = row.item,
                                    titleLines = RowLines.clamp(settings.titleLines),
                                    detailLines = RowLines.clamp(settings.detailLines),
                                    showsComputer = placeVisibility.showsComputer,
                                    showsWorkspace = placeVisibility.showsWorkspace,
                                    showsPullRequest = true,
                                    onClick = {
                                        val pane = row.item.paneId ?: return@TerminalAgentRow
                                        val key = PaneKey(row.item.computer.device, pane)
                                        if (row.item.opensAsChat) onOpenChat(key, row.item.title)
                                        else onOpenTerm(key, row.item.title)
                                    },
                                    onToggleFavorite = favPane?.let { pane ->
                                        { fleet.setFavorite(PaneKey(row.item.computer.device, pane), !row.item.favorite) }
                                    },
                                    onOpenWorkspace = { onOpenWorkspace(WorkspaceKey(row.item.computer.device, row.item.workspace.id)) },
                                )
                            }
                        }
                    }
                }
            }
            item { Spacer(Modifier.height(72.dp)) }
        }
    }
}

@Composable
private fun EmptyOnboardingView(
    nearbyCount: Int,
    onPair: () -> Unit,
    onExploreDemo: () -> Unit,
) {
    Column(
        modifier = Modifier.fillMaxSize().padding(24.dp),
        verticalArrangement = Arrangement.Center,
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Surface(
            color = MaterialTheme.colorScheme.primaryContainer,
            shape = MaterialTheme.shapes.extraLarge,
            modifier = Modifier.size(72.dp),
        ) {
            Box(contentAlignment = Alignment.Center) {
                Icon(Icons.Default.Computer, contentDescription = null, tint = MaterialTheme.colorScheme.onPrimaryContainer, modifier = Modifier.size(36.dp))
            }
        }
        Spacer(Modifier.height(20.dp))
        Text("Control Sheprd from Android", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
        Spacer(Modifier.height(8.dp))
        Text(
            "Pair with Sheprd on your Mac, Linux, or Windows computer to monitor agents, approve permissions, review diffs, and run terminals over end-to-end encrypted connections.",
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(Modifier.height(24.dp))
        Button(onClick = onPair, modifier = Modifier.fillMaxWidth()) {
            Icon(Icons.Default.QrCodeScanner, contentDescription = null)
            Spacer(Modifier.width(8.dp))
            Text(if (nearbyCount > 0) "Pair Nearby Computer ($nearbyCount found)" else "Pair a Computer")
        }
        Spacer(Modifier.height(10.dp))
        OutlinedCard(modifier = Modifier.fillMaxWidth().clickable(onClick = onExploreDemo)) {
            Row(
                modifier = Modifier.padding(16.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Icon(Icons.Default.PlayArrow, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                Column(Modifier.weight(1f)) {
                    Text("Explore the Demo", style = MaterialTheme.typography.titleSmall)
                    Text(
                        "Try chats, live effects, permissions, diffs, PRs, and terminals with sample data.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}
