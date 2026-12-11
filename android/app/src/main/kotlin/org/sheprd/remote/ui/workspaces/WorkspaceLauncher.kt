package org.sheprd.remote.ui.workspaces

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.DeleteForever
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.Terminal
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import org.sheprd.model.AgentChoice
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.ui.design.AgentIcon
import org.sheprd.remote.ui.design.AgentIconSize

/** The tab id the launcher uses for the terminal while it starts. */
internal const val TERMINAL_LAUNCH_ID = "\u0000terminal"

/**
 * The agent offered as a big tile beside the terminal (the one last started, else the first),
 * and the others, folded below it, in the order the daemon offers them.
 */
internal data class LauncherAgents(val recent: AgentChoice?, val others: List<AgentChoice>) {
    companion object {
        fun of(agents: List<AgentChoice>, recentAgent: String?): LauncherAgents {
            val recent = agents.firstOrNull { !recentAgent.isNullOrBlank() && it.id == recentAgent } ?: agents.firstOrNull()
            return LauncherAgents(recent, agents.filter { it.id != recent?.id })
        }

        /** Badges the folded row previews before counting the rest, so the label keeps its line. */
        const val PREVIEWED = 4
    }

    /** The folded row's badges, and how many more agents it counts after them. */
    val preview: List<AgentChoice> get() = others.take(if (others.size > PREVIEWED) PREVIEWED - 1 else PREVIEWED)
    val unpreviewed: Int get() = others.size - preview.size
}

/**
 * Deleting a linked worktree, with its [changes] uncommitted files discarded when there are any,
 * and the computer's [refusal] when it turned down a delete that did not discard them.
 */
internal data class WorktreeDeletion(val changes: Int, val refusal: String? = null) {
    val discards: Boolean get() = changes > 0
    val question: String get() = if (discards) "Delete this worktree and its changes?" else "Delete this worktree?"
    val action: String get() = if (discards) "Discard Changes and Delete" else "Delete"
    val consequence: String get() = listOfNotNull(
        when {
            changes == 1 -> "Its uncommitted change is lost and cannot be recovered."
            changes > 1 -> "Its $changes uncommitted changes are lost and cannot be recovered."
            else -> null
        },
        "Its checkout is removed from the computer and the workspace closes, ending its tabs. Its branch stays.",
    ).joinToString(" ").let { effect -> refusal?.takeIf { it.isNotBlank() }?.let { "$it\n\n$effect" } ?: effect }

    companion object {
        /**
         * Whether a delete that kept changes was refused for changes made since they were counted
         * (409); an archive script or a main checkout is refused too, but discarding would not help.
         */
        fun isConflict(failure: Throwable, discarded: Boolean): Boolean =
            !discarded && (failure as? RemoteStatusException)?.statusCode == 409
    }
}

/** How long a load that failed waits before it is tried again, as the iOS app does. */
private const val LOAD_RETRY_MS = 3_000L

/** Runs [load] until it succeeds, telling [onFailure] of each failure; ends early only when cancelled. */
internal suspend fun <T> retryUntilLoaded(load: suspend () -> Result<T>, onFailure: (Throwable) -> Unit): T {
    while (true) {
        val result = load()
        // A cancelled load can come back as a failure, which is not one to show.
        currentCoroutineContext().ensureActive()
        result.onSuccess { return it }.onFailure(onFailure)
        delay(LOAD_RETRY_MS)
    }
}

/** Said of a load that failed without a reason. */
private const val NO_ANSWER = "The computer did not answer."

/** The agents a workspace's launcher offers, kept while [load] reads them again. */
@Stable
internal class LauncherAgentsLoad(private val load: suspend () -> Result<List<AgentChoice>>) {
    var agents by mutableStateOf<List<AgentChoice>>(emptyList())
        private set

    /** Why the last load failed, until one succeeds. */
    var problem by mutableStateOf<String?>(null)
        private set

    /** Loads are numbered as they start, so one that ends late never replaces a later one's answer. */
    private var started = 0
    private var settled = 0

    /** Reads the agents on a new connection, trying again until it can; quiet while some are offered. */
    suspend fun follow() {
        retryUntilLoaded({ read {} }) { if (agents.isEmpty()) failed(it) }
    }

    /** Reads the agents once, as a pull asks, saying why when it cannot. */
    suspend fun refresh() {
        read(::failed)
    }

    /**
     * Drops the problem, as the computer's own status says why nothing loads now, and the loads
     * under way, as the next connection reads the agents again.
     */
    fun disconnected() {
        settled = started
        problem = null
    }

    private suspend fun read(onFailure: (Throwable) -> Unit): Result<List<AgentChoice>> {
        val turn = ++started
        val answer = load()
        if (turn > settled) {
            answer.onSuccess {
                settled = turn
                agents = it
                problem = null
            }.onFailure(onFailure)
        }
        return answer
    }

    private fun failed(reason: Throwable) {
        problem = reason.message ?: NO_ANSWER
    }
}

/** Says why the agents did not load, and whether they are tried again without a pull. */
internal fun agentsProblemText(loading: Boolean, problem: String): String =
    if (loading) "Couldn't load agents, trying again: $problem" else "Couldn't refresh agents: $problem"

private val GroupShape = RoundedCornerShape(20.dp)

/**
 * One tap starts a terminal or the agent last started, as the two most likely tabs, with the
 * other agents folded below them, as the iOS app's launcher does. While [loadingAgents], a tile
 * holds the agent's place. [agentsProblem] shows below the tiles once a load has failed.
 */
@Composable
internal fun WorkspaceLauncher(
    agents: List<AgentChoice>,
    loadingAgents: Boolean,
    agentsProblem: String?,
    recentAgent: String?,
    enabled: Boolean,
    starting: String?,
    onTerminal: () -> Unit,
    onAgent: (AgentChoice) -> Unit,
) {
    val choice = LauncherAgents.of(agents, recentAgent)
    var showsOthers by rememberSaveable { mutableStateOf(false) }
    SectionLabel("New tab")
    Column(Modifier.fillMaxWidth().clip(GroupShape).background(MaterialTheme.colorScheme.surfaceContainer)) {
        Row(Modifier.padding(12.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            BigTile("Terminal", starting == TERMINAL_LAUNCH_ID, enabled, onTerminal, Modifier.weight(1f)) {
                Box(
                    Modifier.size(40.dp).clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.secondaryContainer),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Default.Terminal, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.onSecondaryContainer)
                }
            }
            choice.recent?.let { recent ->
                BigTile(recent.name, starting == recent.id, enabled, { onAgent(recent) }, Modifier.weight(1f)) {
                    AgentIcon(agent = recent.id, size = AgentIconSize.LARGE)
                }
            }
            if (loadingAgents) {
                BigTile("Agents", busy = true, enabled = false, {}, Modifier.weight(1f), description = "Loading agents") {}
            }
        }
        if (agentsProblem != null) {
            Text(
                agentsProblemText(loadingAgents, agentsProblem),
                Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (choice.others.isNotEmpty()) {
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            val turn by animateFloatAsState(if (showsOthers) 180f else 0f, label = "chevron")
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { showsOthers = !showsOthers }
                    .heightIn(min = 56.dp)
                    .padding(horizontal = 16.dp)
                    .semantics { stateDescription = if (showsOthers) "Shown" else "Hidden" },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Other agents", Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
                AnimatedVisibility(!showsOthers) {
                    Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                        choice.preview.forEach { AgentIcon(agent = it.id, size = AgentIconSize.SMALL) }
                        if (choice.unpreviewed > 0) {
                            Text(
                                "+${choice.unpreviewed}",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
                Spacer(Modifier.size(8.dp))
                Icon(Icons.Default.ExpandMore, null, Modifier.rotate(turn), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            AnimatedVisibility(showsOthers) {
                Column {
                    choice.others.forEach { agent ->
                        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                        ListRow(
                            label = agent.name,
                            enabled = enabled,
                            busy = starting == agent.id,
                            description = "New ${agent.name} tab",
                            onClick = { onAgent(agent) },
                        ) { AgentIcon(agent = agent.id, size = AgentIconSize.MEDIUM) }
                    }
                }
            }
        }
    }
}

/** Closing the workspace, and deleting its worktree when it is a linked one, as red list rows. */
@Composable
internal fun WorkspaceEndings(
    linked: Boolean,
    enabled: Boolean,
    onClose: () -> Unit,
    onDelete: () -> Unit,
) {
    val red = MaterialTheme.colorScheme.error
    Column(Modifier.padding(top = 16.dp)) {
        Column(Modifier.fillMaxWidth().clip(GroupShape).background(MaterialTheme.colorScheme.surfaceContainer)) {
            ListRow("Close Workspace", enabled, busy = false, color = red, onClick = onClose) { EndingIcon(Icons.Default.Close) }
            if (linked) {
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
                ListRow("Delete Worktree", enabled, busy = false, color = red, onClick = onDelete) { EndingIcon(Icons.Default.DeleteForever) }
            }
        }
        if (linked) {
            Text(
                "Deleting asks before discarding uncommitted changes, and leaves a checkout with an archive script for Sheprd.",
                Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun EndingIcon(icon: ImageVector) {
    Icon(icon, null, Modifier.size(22.dp), tint = MaterialTheme.colorScheme.error)
}

@Composable
private fun SectionLabel(text: String) {
    Text(
        text.uppercase(),
        Modifier.padding(start = 16.dp, top = 8.dp, bottom = 8.dp),
        style = MaterialTheme.typography.labelMedium,
        fontWeight = FontWeight.Bold,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun BigTile(
    name: String,
    busy: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
    modifier: Modifier,
    description: String = "New $name tab",
    icon: @Composable () -> Unit,
) {
    Column(
        modifier
            .clip(RoundedCornerShape(16.dp))
            .background(MaterialTheme.colorScheme.surface)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description }
            .padding(vertical = 14.dp, horizontal = 8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        Box(Modifier.size(40.dp), contentAlignment = Alignment.Center) {
            if (busy) Spinner(28.dp) else icon()
        }
        Text(name, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun ListRow(
    label: String,
    enabled: Boolean,
    busy: Boolean,
    description: String? = null,
    color: Color = MaterialTheme.colorScheme.onSurface,
    onClick: () -> Unit,
    icon: @Composable () -> Unit,
) {
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .let { m -> if (description != null) m.semantics { contentDescription = description } else m }
            .heightIn(min = 56.dp)
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        icon()
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge, color = color, maxLines = 1, overflow = TextOverflow.Ellipsis)
        if (busy) Spinner(20.dp)
    }
}

@Composable
private fun Spinner(size: Dp) {
    CircularProgressIndicator(Modifier.size(size), strokeWidth = 2.dp)
}
