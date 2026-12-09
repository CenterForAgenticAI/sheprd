package org.sheprd.remote.ui.workspaces

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.sheprd.model.AgentInstallStage
import org.sheprd.model.AuthState
import org.sheprd.model.ChatCommand
import org.sheprd.model.ManagedAgent
import org.sheprd.model.ManagedAgentsStatus
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.ui.chat.AgentAuthCard

/**
 * Displays installed and missing ACP coding agents on one paired computer
 * (`GET /api/v2/agents`), letting the user install missing agents or run
 * headless OAuth / device-code / API-key sign-in directly from Android.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ComputerAgentsCard(
    fleet: FleetController,
    device: String,
    computerName: String,
    online: Boolean,
) {
    val scope = rememberCoroutineScope()
    var status by remember(device) { mutableStateOf<ManagedAgentsStatus?>(null) }
    var loading by remember(device) { mutableStateOf(false) }
    var unsupported by remember(device) { mutableStateOf(false) }
    var problem by remember(device) { mutableStateOf<String?>(null) }
    var startingInstalls by remember(device) { mutableStateOf<Set<String>>(emptySet()) }
    var authAgentId by remember(device) { mutableStateOf<String?>(null) }
    var authInFlight by remember(device) { mutableStateOf(false) }
    var authCompletedName by remember(device) { mutableStateOf<String?>(null) }

    fun applyStatus(latest: ManagedAgentsStatus) {
        status = latest
        startingInstalls = startingInstalls.filterNot { id ->
            latest.agents.any { it.id == id && (it.installed || it.install.stage != AgentInstallStage.IDLE) }
        }.toSet()
        val activeId = authAgentId
        if (authInFlight && activeId != null) {
            val agent = latest.agents.firstOrNull { it.id == activeId }
            if (agent != null && agent.auth == null && agent.authenticated) {
                authInFlight = false
                authCompletedName = agent.name
            }
        }
    }

    suspend fun refresh() {
        if (!online) return
        if (status == null) loading = true
        val res = fleet.loadComputerAgents(device)
        loading = false
        res.onSuccess { latest ->
            unsupported = false
            problem = null
            applyStatus(latest)
        }.onFailure { err ->
            if (err is RemoteStatusException && err.statusCode == 404) {
                unsupported = true
                status = null
            }
        }
    }

    LaunchedEffect(device, online) {
        if (!online) return@LaunchedEffect
        while (true) {
            refresh()
            val fast = status?.hasActiveWork == true || authAgentId != null || startingInstalls.isNotEmpty()
            delay(if (fast) 1500L else 8000L)
        }
    }

    if (!online && status == null) return

    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Coding Agents", style = MaterialTheme.typography.titleSmall)
                if (online && !unsupported) {
                    IconButton(
                        onClick = { scope.launch { refresh() } },
                        enabled = !loading,
                        modifier = Modifier.size(32.dp),
                    ) {
                        Icon(Icons.Default.Refresh, contentDescription = "Refresh coding agents", modifier = Modifier.size(18.dp))
                    }
                }
            }

            if (unsupported) {
                Text(
                    "Update Sheprd on $computerName to install or sign in to coding agents from this device.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            } else {
                val agents = status?.agents.orEmpty()
                if (agents.isEmpty() && loading) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                        Text(
                            "Checking coding agents…",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                } else {
                    agents.forEachIndexed { idx, agent ->
                        if (idx > 0) HorizontalDivider()
                        ManagedAgentRow(
                            agent = agent,
                            online = online,
                            installing = agent.install.stage == AgentInstallStage.INSTALLING || agent.id in startingInstalls,
                            onInstall = {
                                problem = null
                                startingInstalls = startingInstalls + agent.id
                                scope.launch {
                                    fleet.installComputerAgent(device, agent.id)
                                        .onSuccess { applyStatus(it) }
                                        .onFailure { problem = it.message ?: "Could not start installation." }
                                    startingInstalls = startingInstalls - agent.id
                                }
                            },
                            onSignIn = {
                                problem = null
                                authCompletedName = null
                                authInFlight = agent.auth != null
                                authAgentId = agent.id
                            },
                        )
                    }
                }
            }

            problem?.let { err ->
                Text(err, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
            }
        }
    }

    val openId = authAgentId
    if (openId != null) {
        val currentAgent = status?.agents?.firstOrNull { it.id == openId }
        ModalBottomSheet(onDismissRequest = {
            authAgentId = null
            authInFlight = false
            authCompletedName = null
        }) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(bottom = 24.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                val doneName = authCompletedName
                if (doneName != null) {
                    Card(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.secondaryContainer),
                    ) {
                        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Icon(Icons.Default.CheckCircle, contentDescription = null, tint = MaterialTheme.colorScheme.primary)
                                Text("Signed in to $doneName", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
                            }
                            Text("$doneName is now ready to use on $computerName.", style = MaterialTheme.typography.bodySmall)
                            Button(onClick = {
                                authAgentId = null
                                authInFlight = false
                                authCompletedName = null
                            }) {
                                Text("Done")
                            }
                        }
                    }
                } else if (currentAgent != null) {
                    val prompt = currentAgent.auth ?: currentAgent.initialAuthPrompt()
                    AgentAuthCard(
                        auth = prompt,
                        onCommand = { cmd ->
                            problem = null
                            scope.launch {
                                val res = when (cmd) {
                                    is ChatCommand.StartAuth -> {
                                        authInFlight = true
                                        fleet.startComputerAgentAuth(device, currentAgent.id, cmd.methodId)
                                    }
                                    is ChatCommand.SubmitAuthCode -> {
                                        authInFlight = true
                                        fleet.submitComputerAgentAuth(device, currentAgent.id, cmd.value)
                                    }
                                    ChatCommand.CancelAuth -> {
                                        authInFlight = false
                                        fleet.cancelComputerAgentAuth(device, currentAgent.id)
                                    }
                                    else -> null
                                }
                                res?.onSuccess { applyStatus(it) }
                                    ?.onFailure { problem = it.message ?: "Sign-in request failed." }
                            }
                        },
                    )
                }
                problem?.let { err ->
                    Text(
                        err,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                        modifier = Modifier.padding(horizontal = 16.dp),
                    )
                }
                Spacer(Modifier.height(8.dp))
            }
        }
    }
}

@Composable
private fun ManagedAgentRow(
    agent: ManagedAgent,
    online: Boolean,
    installing: Boolean,
    onInstall: () -> Unit,
    onSignIn: () -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(agent.name, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                val subtitle = when {
                    installing -> agent.install.detail ?: "Installing ${agent.name}…"
                    agent.installed && agent.auth?.state is AuthState.InProgress -> "Signing in…"
                    agent.installed && agent.authenticated -> "Installed · Signed in"
                    agent.installed -> "Installed · Sign in required"
                    else -> "Not installed"
                }
                val color = when {
                    installing -> MaterialTheme.colorScheme.onSurfaceVariant
                    agent.installed && agent.authenticated -> MaterialTheme.colorScheme.primary
                    agent.installed -> MaterialTheme.colorScheme.tertiary
                    else -> MaterialTheme.colorScheme.onSurfaceVariant
                }
                Text(subtitle, style = MaterialTheme.typography.bodySmall, color = color)
            }
            when {
                installing -> CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp)
                agent.installed && agent.authMethods.isNotEmpty() -> {
                    if (agent.authenticated) {
                        OutlinedButton(onClick = onSignIn, enabled = online) {
                            Text("Re-auth")
                        }
                    } else {
                        FilledTonalButton(onClick = onSignIn, enabled = online) {
                            Text("Sign In")
                        }
                    }
                }
                !agent.installed && agent.installable -> {
                    Button(onClick = onInstall, enabled = online) {
                        Text(if (agent.install.stage == AgentInstallStage.FAILED) "Retry" else "Install")
                    }
                }
            }
        }
        if (agent.install.stage == AgentInstallStage.FAILED && !agent.install.detail.isNullOrBlank()) {
            Text(
                agent.install.detail!!,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.error,
            )
        }
    }
}
