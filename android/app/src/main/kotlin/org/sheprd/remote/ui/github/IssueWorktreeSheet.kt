package org.sheprd.remote.ui.github

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AccountTree
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.ChevronRight
import androidx.compose.material.icons.filled.Computer
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.sheprd.github.ComputerWorkspaces
import org.sheprd.github.IssueWorktrees
import org.sheprd.model.Home
import org.sheprd.model.NewOptions
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.PaneKey
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.ui.workspaces.ComputerSelectField
import org.sheprd.remote.ui.workspaces.ComputerSelectOption

private data class ComputerChoice(
    val machine: MachineState,
    val checkout: Home.Workspace?,
    val blocked: String?,
) {
    val id: String get() = machine.computer.device
}

private enum class WorktreeOpenMode(val label: String) {
    CHAT("Chat"),
    TERMINAL("Terminal"),
}

/**
 * Lists active worktrees for a GitHub issue or creates a new worktree & branch
 * named for the issue on a paired computer holding a checkout of its repository.
 * Mirrors iOS `IssueWorktreeSheet` and `IssueWorktreeForm`.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun IssueWorktreeSheet(
    fleet: FleetController,
    worktrees: IssueWorktrees,
    computers: List<ComputerWorkspaces>,
    title: String?,
    issueUrl: String?,
    startsInForm: Boolean = false,
    onDismiss: () -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onCreatedChat: (PaneKey, String) -> Unit,
    onCreatedTerm: (PaneKey, String) -> Unit,
) {
    val activePlaces = remember(worktrees, computers) { worktrees.places(computers) }
    var showForm by remember(worktrees, startsInForm) {
        mutableStateOf(startsInForm || activePlaces.isEmpty())
    }

    // Fully expanded only: a half-expanded sheet re-anchors and jumps when the
    // form's height changes, such as when toggling the issue switch.
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheetState) {
        if (!showForm && activePlaces.isNotEmpty()) {
            val totalCount = activePlaces.sumOf { it.workspaces.size }
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 20.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    "Worktrees for #${worktrees.number}",
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    if (totalCount == 1) "1 workspace is working on #${worktrees.number}."
                    else "$totalCount workspaces are working on #${worktrees.number}.",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )

                activePlaces.forEach { group ->
                    Text(
                        group.computer,
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.primary,
                    )
                    group.workspaces.forEach { ws ->
                        Card(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable {
                                    onDismiss()
                                    onOpenWorkspace(WorkspaceKey(group.device, ws.id))
                                },
                            shape = MaterialTheme.shapes.medium,
                            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth().padding(14.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                Icon(
                                    Icons.Default.Computer,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.primary,
                                    modifier = Modifier.size(20.dp),
                                )
                                Column(modifier = Modifier.weight(1f)) {
                                    Text(
                                        ws.label.ifBlank { ws.worktree?.label ?: ws.cwd.substringAfterLast('/') },
                                        style = MaterialTheme.typography.titleSmall,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    val branch = ws.github?.branch ?: ws.branch
                                    if (!branch.isNullOrBlank()) {
                                        Text(
                                            branch,
                                            style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    }
                                }
                                Icon(
                                    Icons.Default.ChevronRight,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                    }
                }

                Button(
                    onClick = { showForm = true },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(Icons.Default.AccountTree, contentDescription = null, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(8.dp))
                    Text("Create Another Worktree")
                }
                Spacer(Modifier.height(16.dp))
            }
        } else {
            IssueWorktreeFormContent(
                fleet = fleet,
                worktrees = worktrees,
                computers = computers,
                title = title,
                issueUrl = issueUrl,
                onDismiss = onDismiss,
                onCreatedChat = onCreatedChat,
                onCreatedTerm = onCreatedTerm,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class, ExperimentalMaterial3Api::class)
@Composable
private fun IssueWorktreeFormContent(
    fleet: FleetController,
    worktrees: IssueWorktrees,
    computers: List<ComputerWorkspaces>,
    title: String?,
    issueUrl: String?,
    onDismiss: () -> Unit,
    onCreatedChat: (PaneKey, String) -> Unit,
    onCreatedTerm: (PaneKey, String) -> Unit,
) {
    val state by fleet.state.collectAsState()
    val scope = rememberCoroutineScope()

    val choices = remember(state.machines, computers, worktrees) {
        state.machines.map { machine ->
            val cw = computers.firstOrNull { it.device == machine.computer.device }
                ?: ComputerWorkspaces(machine.computer.device, machine.computer.name, emptyList())
            val checkout = worktrees.checkout(cw)
            val blocked = when {
                machine.status != MachineLinkState.ONLINE -> "Not connected"
                checkout == null -> "No checkout of ${worktrees.repository}"
                else -> null
            }
            ComputerChoice(machine = machine, checkout = checkout, blocked = blocked)
        }.sortedBy { if (it.blocked == null) 0 else 1 }
    }

    var selectedDevice by remember(worktrees) { mutableStateOf<String?>(null) }
    val chosen = remember(choices, selectedDevice) {
        val available = choices.filter { it.blocked == null }
        available.firstOrNull { it.id == selectedDevice } ?: available.firstOrNull()
    }

    val seededPrompt = remember(worktrees, issueUrl) {
        IssueWorktrees.seedPrompt(worktrees.number, worktrees.repository, issueUrl)
    }

    var branch by remember(worktrees) { mutableStateOf(worktrees.defaultBranch) }
    var options by remember { mutableStateOf<NewOptions?>(null) }
    var loadedFrom by remember { mutableStateOf<String?>(null) }
    var supportsShell by remember { mutableStateOf(false) }
    var openMode by remember { mutableStateOf(WorktreeOpenMode.CHAT) }
    var selectedAgent by remember { mutableStateOf("claude") }
    var includeIssue by remember { mutableStateOf(false) }
    var prompt by remember { mutableStateOf("") }
    var creating by remember { mutableStateOf(false) }
    var error by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(chosen?.id) {
        val target = chosen ?: return@LaunchedEffect
        val checkout = target.checkout ?: return@LaunchedEffect
        if (loadedFrom == target.id) return@LaunchedEffect
        loadedFrom = null
        options = null
        supportsShell = false
        openMode = WorktreeOpenMode.CHAT
        error = null
        fleet.newOptions(target.id)
            .onSuccess { opt ->
                options = opt
                opt.agent(selectedAgent)?.id?.let { selectedAgent = it }
                val sources = fleet.newSources(target.id, checkout.cwd)
                supportsShell = sources != null
                if (!supportsShell) openMode = WorktreeOpenMode.CHAT
                loadedFrom = target.id
            }
            .onFailure { err ->
                error = err.message
            }
    }

    val trimmedBranch = branch.trim()
    val branchValid = trimmedBranch.isNotEmpty() && !trimmedBranch.any { it.isWhitespace() } && !trimmedBranch.contains("..")
    val ready = chosen != null &&
        loadedFrom == chosen.id &&
        branchValid &&
        ((supportsShell && openMode == WorktreeOpenMode.TERMINAL) || selectedAgent.isNotBlank())

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            "Worktree for #${worktrees.number}",
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.SemiBold,
        )
        Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(
                "#${worktrees.number} ${title.orEmpty()}".trim(),
                style = MaterialTheme.typography.titleSmall,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                worktrees.repository,
                style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }

        OutlinedTextField(
            value = branch,
            onValueChange = { branch = it },
            label = { Text("Branch") },
            supportingText = { Text("Creates a new worktree and branch from the checkout's branch.") },
            singleLine = true,
            textStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
            modifier = Modifier.fillMaxWidth(),
        )

        Text("Computer", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
        if (choices.isEmpty()) {
            Text("No paired computers.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        } else {
            val selectOptions = remember(choices) {
                choices.map { choice ->
                    ComputerSelectOption(
                        id = choice.id,
                        name = choice.machine.computer.name,
                        subtitle = choice.blocked ?: choice.checkout?.cwd.orEmpty(),
                        online = choice.machine.status == MachineLinkState.ONLINE,
                        enabled = choice.blocked == null,
                    )
                }
            }
            ComputerSelectField(
                options = selectOptions,
                selectedId = chosen?.id,
                enabled = !creating,
                onSelect = { selectedDevice = it },
            )
        }

        if (chosen != null && loadedFrom == chosen.id) {
            if (supportsShell) {
                Text("Opens in", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                    WorktreeOpenMode.entries.forEachIndexed { idx, mode ->
                        SegmentedButton(
                            selected = openMode == mode,
                            onClick = { openMode = mode },
                            shape = SegmentedButtonDefaults.itemShape(idx, WorktreeOpenMode.entries.size),
                        ) {
                            Text(mode.label)
                        }
                    }
                }
            }

            if (!supportsShell || openMode == WorktreeOpenMode.CHAT) {
                options?.agents?.takeIf { it.isNotEmpty() }?.let { agents ->
                    Text("Agent", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary)
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        agents.forEach { agent ->
                            FilterChip(
                                selected = selectedAgent == agent.id,
                                onClick = { selectedAgent = agent.id },
                                label = { Text(agent.name) },
                            )
                        }
                    }
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(modifier = Modifier.weight(1f).padding(end = 12.dp)) {
                        Text("Include issue #${worktrees.number}", style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
                        // Always shown so toggling never changes the form's height.
                        Text(
                            "Includes only the issue number and link, not its body.",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Switch(
                        checked = includeIssue,
                        onCheckedChange = { checked ->
                            includeIssue = checked
                            if (checked) {
                                if (prompt.isBlank()) prompt = seededPrompt
                            } else if (prompt == seededPrompt) {
                                prompt = ""
                            }
                        },
                    )
                }

                OutlinedTextField(
                    value = prompt,
                    onValueChange = { prompt = it },
                    label = { Text("First prompt (optional)") },
                    // Fixed height: the seeded issue prompt fills it without resizing the sheet.
                    minLines = 4,
                    maxLines = 4,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        } else if (chosen != null && error == null) {
            Row(
                modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
                horizontalArrangement = Arrangement.Center,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp)
                Spacer(Modifier.width(10.dp))
                Text("Loading computer options…", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }

        if (error != null) {
            Text(error!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
        }

        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.End,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            TextButton(onClick = onDismiss, enabled = !creating) { Text("Cancel") }
            Spacer(Modifier.width(8.dp))
            Button(
                enabled = ready && !creating,
                onClick = {
                    val target = chosen ?: return@Button
                    val checkout = target.checkout ?: return@Button
                    val opensShell = supportsShell && openMode == WorktreeOpenMode.TERMINAL
                    val chatTitle = if (opensShell) "Terminal"
                    else options?.agents?.firstOrNull { it.id == selectedAgent }?.name ?: "Chat"
                    val wsTitle = "#${worktrees.number} ${title.orEmpty()}".trim().take(80)
                    creating = true
                    error = null
                    scope.launch {
                        fleet.createWorkspace(
                            target.id,
                            NewWorkspaceRequest(
                                cwd = checkout.cwd,
                                branch = trimmedBranch,
                                agent = selectedAgent.ifBlank { "claude" },
                                prompt = if (opensShell) "" else prompt.trim(),
                                session = checkout.session,
                                title = wsTitle,
                                opens = if (opensShell) "shell" else null,
                            ),
                        ).onSuccess { pane ->
                            creating = false
                            onDismiss()
                            if (pane != null) {
                                if (opensShell) onCreatedTerm(pane, wsTitle)
                                else onCreatedChat(pane, chatTitle)
                            }
                        }.onFailure { err ->
                            creating = false
                            error = err.message ?: "Could not create worktree"
                        }
                    }
                },
            ) {
                if (creating) {
                    CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onPrimary)
                    Spacer(Modifier.width(8.dp))
                }
                Text(
                    when {
                        creating -> "Creating…"
                        chosen != null -> "Create on ${chosen.machine.computer.name}"
                        else -> "Create Worktree"
                    },
                )
            }
        }
        Spacer(Modifier.height(16.dp))
    }
}
