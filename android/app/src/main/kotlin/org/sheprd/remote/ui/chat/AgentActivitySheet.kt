package org.sheprd.remote.ui.chat

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.CallMerge
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Checklist
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Description
import androidx.compose.material.icons.rounded.Error
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.Layers
import androidx.compose.material.icons.rounded.MonitorHeart
import androidx.compose.material.icons.rounded.RadioButtonUnchecked
import androidx.compose.material.icons.rounded.Stop
import androidx.compose.material.icons.rounded.StopCircle
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.ModalBottomSheetProperties
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextOverflow
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.sheprd.github.GitHubPullSummary
import org.sheprd.github.GitHubTextSanitizer
import org.sheprd.model.AgentActivity
import org.sheprd.model.AgentActivityGroup
import org.sheprd.model.AgentActivityKind
import org.sheprd.model.AgentActivityState
import org.sheprd.model.ChangedText
import org.sheprd.model.ChatPullRequest
import org.sheprd.model.ChatRail
import org.sheprd.model.DiffLine
import org.sheprd.model.Home
import org.sheprd.model.PlanEntry
import org.sheprd.model.PlanStatus
import org.sheprd.model.RailPicks
import org.sheprd.model.RailVerdict
import org.sheprd.model.RowText
import org.sheprd.model.Transcript
import org.sheprd.remote.ui.design.EmptyState
import org.sheprd.remote.ui.design.IconCircleButton
import org.sheprd.remote.ui.design.PullRequestPill
import org.sheprd.remote.ui.design.ButtonRole
import org.sheprd.remote.ui.design.SheprdButton
import org.sheprd.remote.ui.design.settingsPositionFor
import org.sheprd.remote.ui.design.StatusLine
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.WorkingOrbit
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.theme.LocalCodeFontFamily

/** Ended activities listed per section at most; the rest are counted. */
private const val ENDED_ROWS = 24

/** Lines of a file's change shown at most; the rest are counted. */
private const val DIFF_LINES = 60

/**
 * How long a Stop the chat accepted may take to end its activity. An agent
 * that refuses says so only in a notice, so after this the button comes back.
 */
private const val STOP_WAIT_MS = 10_000L

/** The sheet's sections, in the order iOS's `AgentPanel` shows them. */
internal enum class ActivitySection(val title: String, val kind: AgentActivityKind? = null) {
    PULL_REQUESTS("Pull requests"),
    SUBAGENTS("Sub-agents", AgentActivityKind.SUBAGENT),
    SHELLS("Shells", AgentActivityKind.SHELL),
    MONITORS("Monitors", AgentActivityKind.MONITOR),
    PLAN("Plan"),
    CHANGED("Changed"),
    ;

    /** How many rows the section has; a section with none stays away. */
    fun count(transcript: Transcript): Int = when (this) {
        PULL_REQUESTS -> transcript.pullRequests.size
        SUBAGENTS, SHELLS, MONITORS -> kind?.let { transcript.activityGroup(it) }?.let { it.running.size + it.ended.size } ?: 0
        PLAN -> transcript.plan.size
        CHANGED -> transcript.changedFiles.size
    }

    companion object {
        /** The sections `transcript` has something for. */
        fun shown(transcript: Transcript, workers: List<Home.ChatRow> = emptyList()): List<ActivitySection> =
            entries.filter { it.count(transcript) > 0 || (it == SUBAGENTS && workers.isNotEmpty()) }
    }
}

/** What the phone read of [this] from GitHub, or null for a pull request not among [known]. */
internal fun ChatPullRequest.listed(known: List<GitHubPullSummary>): GitHubPullSummary? =
    known.firstOrNull {
        it.host == "github.com" && it.number == number && it.fullRepo.equals(repo, ignoreCase = true)
    }

/**
 * The pull request to open for [this], or null when its repository name is
 * malformed. Merged once the agent merged it, as a merge is never undone and
 * the phone's reads may predate it; else as those reads know it; else unknown.
 */
internal fun ChatPullRequest.summary(known: List<GitHubPullSummary>): GitHubPullSummary? {
    val (rawOwner, rawName) = ownerAndName ?: return null
    val owner = GitHubTextSanitizer.validName(rawOwner) ?: return null
    val name = GitHubTextSanitizer.validName(rawName) ?: return null
    val found = listed(known) ?: GitHubPullSummary(
        owner = owner,
        repo = name,
        number = number,
        title = "Pull request #$number",
        // Never the chat's own `url`, which could lead elsewhere than the name shown.
        url = "https://github.com/$owner/$name/pull/$number",
        tone = Home.PullRequest.Tone.OTHER,
    )
    return if (ChatPullRequest.Action.MERGED in actions) found.copy(state = "MERGED", tone = Home.PullRequest.Tone.MERGED) else found
}

/** The repository, then what the agent did to the pull request. */
internal fun ChatPullRequest.caption(): String {
    // A read goes without saying once the agent did more.
    val did = actions.filter { it != ChatPullRequest.Action.OTHER && (it != ChatPullRequest.Action.VIEWED || actions.size == 1) }
        .joinToString(", ") { if (it == ChatPullRequest.Action.READY) "marked ready" else it.wire }
    return if (did.isEmpty()) repo else "$repo · $did"
}

/** Where the sheet is: its overview when null, else one section's page or one panel's. */
internal sealed interface ActivityPage {
    data class Of(val section: ActivitySection) : ActivityPage
    data class Panel(val key: String) : ActivityPage
}

/** What the sheet's panels and pull requests lead to; [draft] and [send] are null in a chat that takes no prompts. */
internal class RailActions(
    val openPullRequest: (GitHubPullSummary) -> Unit,
    val openWorker: (Home.ChatRow) -> Unit = {},
    val openLink: (String) -> Unit = {},
    val copy: (String) -> Unit = {},
    val draft: ((String) -> Unit)? = null,
    val send: ((String) -> Unit)? = null,
)

/**
 * What runs beside a chat: what needs the person first, then a line each for
 * its pull requests, sub-agents, background shells, monitors, the agent's
 * plan, the files it changed, and the panels agents show, which open as
 * pages of the sheet (`ios/SheprdRemote/Views/AgentPanel.swift`).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AgentActivitySheet(
    transcript: Transcript,
    rail: ChatRail,
    branch: Home.PullRequest?,
    knownPulls: List<GitHubPullSummary>,
    actions: RailActions,
    onDismiss: () -> Unit,
    onWatch: (ChatPullRequest) -> Unit,
    onStopActivity: suspend (String) -> String?,
    workers: List<Home.ChatRow> = emptyList(),
    picks: Map<String, RailPicks> = emptyMap(),
    onPick: (String, (RailPicks) -> RailPicks) -> Unit = { _, _ -> },
) {
    var page by remember { mutableStateOf<ActivityPage?>(null) }
    ModalBottomSheet(
        onDismissRequest = onDismiss,
        // On a page, Back returns to the overview.
        properties = ModalBottomSheetProperties(shouldDismissOnBackPress = page == null),
    ) {
        AgentActivityContent(
            transcript, knownPulls, actions, onStopActivity,
            rail = rail, branch = branch, onWatch = onWatch, page = page, onPage = { page = it },
            workers = workers, picks = picks, onPick = onPick,
        )
    }
}

/**
 * The sheet's scrolling content, apart from the sheet so it can be previewed.
 * [branch] is the pull request of the branch the chat's workspace has out;
 * every other one is only mentioned.
 */
@Composable
internal fun AgentActivityContent(
    transcript: Transcript,
    knownPulls: List<GitHubPullSummary>,
    actions: RailActions,
    onStopActivity: suspend (String) -> String?,
    modifier: Modifier = Modifier,
    rail: ChatRail = ChatRail(),
    branch: Home.PullRequest? = null,
    onWatch: ((ChatPullRequest) -> Unit)? = null,
    page: ActivityPage? = null,
    onPage: (ActivityPage?) -> Unit = {},
    workers: List<Home.ChatRow> = emptyList(),
    picks: Map<String, RailPicks> = emptyMap(),
    onPick: (String, (RailPicks) -> RailPicks) -> Unit = { _, _ -> },
) {
    val scope = rememberCoroutineScope()
    val shown = remember(transcript, branch?.url) { transcript.withPullRequest(branch?.url) }
    var stopping by remember { mutableStateOf(emptySet<String>()) }
    // Why a Stop failed, on the page it was pressed on until that closes.
    var problem by remember(page) { mutableStateOf<String?>(null) }
    val changed = remember(transcript.entries) { transcript.changedFiles }
    val sections = remember(transcript.activities, transcript.plan, shown.pullRequests, changed, workers.isNotEmpty()) {
        ActivitySection.shown(shown, workers)
    }
    val (own, mentioned) = remember(shown.pullRequests, branch?.url) { shown.pullRequests(branch?.url) }
    val verdict = remember(rail, own, branch?.tone, knownPulls) {
        RailVerdict.of(rail, own, branch?.tone ?: own?.summary(knownPulls)?.tone)
    }
    LaunchedEffect(transcript.activities) {
        val running = transcript.activities.filter { it.isRunning }.map { it.callId }.toSet()
        stopping = stopping intersect running
    }

    fun stop(callId: String) {
        if (callId in stopping) return
        stopping = stopping + callId
        problem = null
        scope.launch {
            val failure = onStopActivity(callId)
            if (failure == null) delay(STOP_WAIT_MS) else problem = failure
            stopping = stopping - callId
        }
    }

    // A page whose section or panel went away gives way to the overview.
    val section = (page as? ActivityPage.Of)?.section?.takeIf { it in sections }
    val panel = (page as? ActivityPage.Panel)?.let { at -> rail.all.firstOrNull { it.key == at.key } }
    val paged = section != null || panel != null
    LaunchedEffect(page, paged) { if (page != null && !paged) onPage(null) }
    BackHandler(enabled = paged) { onPage(null) }
    // Each page starts at its own top; the overview keeps its place.
    val overviewList = rememberLazyListState()
    val pageList = remember(page) { LazyListState() }

    LazyColumn(
        modifier = modifier.fillMaxWidth(),
        state = if (paged) pageList else overviewList,
        contentPadding = PaddingValues(start = Tokens.Space.xl, end = Tokens.Space.xl, bottom = Tokens.Space.xxxl),
        verticalArrangement = Arrangement.spacedBy(if (paged) Tokens.Space.m else Tokens.Space.xxs),
    ) {
        item(key = "title") {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (paged) IconCircleButton(Icons.AutoMirrored.Rounded.ArrowBack, "Back to Activity", onClick = { onPage(null) })
                Text(
                    section?.title ?: panel?.panel?.title ?: "Activity",
                    style = MaterialTheme.typography.titleLarge,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.padding(vertical = Tokens.Space.m).semantics { heading() },
                )
            }
        }
        problem?.let { message ->
            item(key = "problem") {
                Text(message, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
            }
        }
        when {
            section != null -> when (section) {
                ActivitySection.PULL_REQUESTS -> {
                    if (own != null) {
                        item(key = "pulls") { PullRequestCard(listOf(own), knownPulls, mentioned = false, actions.openPullRequest) }
                        if (!transcript.readOnly && onWatch != null) item(key = "watch") {
                            SheprdButton("Watch for changes · #${own.number}", onClick = { onWatch(own) }, role = ButtonRole.QUIET)
                        }
                    }
                    if (mentioned.isNotEmpty()) {
                        item(key = "mentioned") {
                            Text(
                                "Mentioned",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        item(key = "mentioned-pulls") {
                            PullRequestCard(mentioned, knownPulls, mentioned = true, actions.openPullRequest)
                        }
                    }
                }
                ActivitySection.SUBAGENTS, ActivitySection.SHELLS, ActivitySection.MONITORS -> section.kind?.let { kind ->
                    if (section == ActivitySection.SUBAGENTS) workerRows(workers, actions.openWorker)
                    activityRows(section, transcript.activityGroup(kind), !transcript.readOnly, stopping, ::stop)
                }
                ActivitySection.PLAN -> item(key = "plan") { PlanCard(transcript.plan) }
                ActivitySection.CHANGED -> changed.forEach { file ->
                    item(key = "file-${file.path}") { ChangedFileCard(file) }
                }
            }
            panel != null -> item(key = "panel-${panel.key}") {
                RailPanelView(
                    panel.panel, actions, owner = panel.owner,
                    picks = picks[panel.key] ?: RailPicks(), onPick = { change -> onPick(panel.key, change) },
                )
            }
            else -> {
                if (verdict != null) item(key = "verdict") {
                    RailVerdictCard(
                        verdict,
                        onPanel = { onPage(ActivityPage.Panel(it)) },
                        onPullRequest = verdict.pull?.summary(knownPulls)?.let { pull -> { actions.openPullRequest(pull) } },
                        modifier = Modifier.padding(bottom = Tokens.Space.l),
                    )
                }
                if (sections.isEmpty() && rail.isEmpty) item(key = "empty") {
                    EmptyState(
                        icon = Icons.Rounded.Layers,
                        title = "Nothing running",
                        message = "Pull requests, sub-agents, shells, the plan, changed files, and panels show here when the agent reports them.",
                    )
                }
                val panels = rail.all.sortedByDescending { it.panel.pinned }
                val count = sections.size + panels.size
                sections.forEachIndexed { index, line ->
                    item(key = line.name) {
                        ActivityLine(
                            icon = line.icon,
                            tint = line.tint(),
                            title = line.title,
                            summary = line.summary(shown, workers),
                            position = settingsPositionFor(index, count),
                            onClick = { onPage(ActivityPage.Of(line)) },
                        )
                    }
                }
                panels.forEachIndexed { index, line ->
                    item(key = "line-${line.key}") {
                        ActivityLine(
                            icon = railIcon(line.panel.icon),
                            tint = MaterialTheme.colorScheme.primary,
                            title = line.panel.title,
                            badge = line.panel.badge,
                            progress = line.panel.belowHeader,
                            position = settingsPositionFor(sections.size + index, count),
                            onClick = { onPage(ActivityPage.Panel(line.key)) },
                        )
                    }
                }
            }
        }
    }
}

/** The one line the overview gives a section. */
internal fun ActivitySection.summary(transcript: Transcript, workers: List<Home.ChatRow> = emptyList()): String = when (this) {
    ActivitySection.PLAN -> "${transcript.plan.count { it.status == PlanStatus.COMPLETED }} of ${transcript.plan.size}"
    ActivitySection.PULL_REQUESTS -> "${count(transcript)}"
    ActivitySection.CHANGED -> count(transcript).let { if (it == 1) "1 file" else "$it files" }
    ActivitySection.SUBAGENTS, ActivitySection.SHELLS, ActivitySection.MONITORS -> {
        val group = kind?.let { transcript.activityGroup(it) }
        val chats = if (this == ActivitySection.SUBAGENTS) workers else emptyList()
        val running = group?.running.orEmpty().size + chats.count { it.workerRunning }
        val ended = group?.ended.orEmpty().size
        when {
            running > 0 -> "$running running"
            chats.isNotEmpty() -> "${ended + chats.size}"
            else -> "$ended ended"
        }
    }
}

private val ActivitySection.icon: ImageVector
    get() = when (this) {
        ActivitySection.PULL_REQUESTS -> Icons.AutoMirrored.Rounded.CallMerge
        ActivitySection.SUBAGENTS -> Icons.Rounded.Groups
        ActivitySection.SHELLS -> Icons.Rounded.Terminal
        ActivitySection.MONITORS -> Icons.Rounded.MonitorHeart
        ActivitySection.PLAN -> Icons.Rounded.Checklist
        ActivitySection.CHANGED -> Icons.Rounded.Description
    }

@Composable
private fun ActivitySection.tint(): Color = when (this) {
    ActivitySection.PULL_REQUESTS -> Tokens.Tone.ready.current
    ActivitySection.SUBAGENTS -> Tokens.Tone.merged.current
    ActivitySection.SHELLS -> Tokens.Status.done.current
    ActivitySection.MONITORS -> Tokens.Tone.held.current
    ActivitySection.PLAN -> Tokens.Tone.waiting.current
    ActivitySection.CHANGED -> MaterialTheme.colorScheme.primary
}

@Composable
internal fun SheetCard(modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(Tokens.Radius.sm),
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        content = content,
    )
}

/** [pulls] in their order, titles dimmed when the chat only mentions them; each pill has its state color once that is known. */
@Composable
private fun PullRequestCard(
    pulls: List<ChatPullRequest>,
    known: List<GitHubPullSummary>,
    mentioned: Boolean,
    onOpen: (GitHubPullSummary) -> Unit,
) {
    SheetCard {
        Column {
            pulls.forEach { pull ->
                val summary = pull.summary(known)
                val title = pull.listed(known)?.title
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .then(if (summary != null) Modifier.clickable(role = Role.Button) { onOpen(summary) } else Modifier)
                        .sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
                        .padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.m),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
                ) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
                        Text(
                            title ?: "Pull request #${pull.number}",
                            style = MaterialTheme.typography.bodyMedium,
                            fontWeight = if (mentioned) FontWeight.Normal else FontWeight.Medium,
                            color = if (mentioned && title != null) MaterialTheme.colorScheme.onSurfaceVariant else Color.Unspecified,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            pull.caption(),
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    // A gray pill would read as a state: until it is known, the title alone names the number.
                    summary?.tone?.takeIf { it != Home.PullRequest.Tone.OTHER }?.let { tone ->
                        PullRequestPill(Home.PullRequest(pull.number, pull.url, tone))
                    }
                    if (summary != null) Chevron()
                }
            }
        }
    }
}

@Composable
internal fun Chevron(expanded: Boolean = false) {
    Icon(
        if (expanded) Icons.Rounded.ExpandMore else Icons.Rounded.ChevronRight,
        contentDescription = null,
        tint = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.size(Tokens.Icon.md),
    )
}

private fun LazyListScope.workerRows(workers: List<Home.ChatRow>, open: (Home.ChatRow) -> Unit) {
    workers.forEach { worker ->
        item(key = "worker-${worker.pane}") {
            SheetCard {
                Row(
                    modifier = Modifier.fillMaxWidth()
                        .clickable(role = Role.Button) { open(worker) }
                        .sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
                        .padding(Tokens.Space.l),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
                ) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xs)) {
                        Text(RowText.title(worker), maxLines = 2, overflow = TextOverflow.Ellipsis)
                        StatusLine(worker)
                    }
                    Chevron()
                }
            }
        }
    }
}

private fun LazyListScope.activityRows(
    section: ActivitySection,
    group: AgentActivityGroup,
    canStop: Boolean,
    stopping: Set<String>,
    onStop: (String) -> Unit,
) {
    group.running.forEach { activity ->
        item(key = "run-${activity.callId}") {
            RunningActivityCard(
                activity = activity,
                mono = section == ActivitySection.SHELLS,
                canStop = canStop && activity.stoppable,
                stopping = activity.callId in stopping,
                onStop = { onStop(activity.callId) },
            )
        }
    }
    if (group.ended.isNotEmpty()) {
        item(key = "ended-${section.name}") { EndedActivitiesCard(group.ended, mono = section == ActivitySection.SHELLS) }
    }
}

@Composable
private fun RunningActivityCard(activity: AgentActivity, mono: Boolean, canStop: Boolean, stopping: Boolean, onStop: () -> Unit) {
    var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(activity.callId) {
        while (true) {
            nowMs = System.currentTimeMillis()
            delay(1_000L)
        }
    }
    SheetCard {
        Row(
            modifier = Modifier.padding(Tokens.Space.l),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
        ) {
            WorkingOrbit(size = Tokens.Icon.sm)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
                ActivityLabel(activity, mono, maxLines = 3)
                activity.detail?.takeIf { it.isNotBlank() }?.let {
                    Text(
                        it,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                TimeText(RowText.elapsedTimerLabel(activity.startedMs, nowMs))
            }
            if (stopping) {
                Box(Modifier.size(Tokens.Size.tapTargetAndroid), contentAlignment = Alignment.Center) {
                    CircularProgressIndicator(Modifier.size(Tokens.Icon.md), strokeWidth = Tokens.Size.orbitStroke)
                }
            } else if (canStop) {
                IconCircleButton(Icons.Rounded.Stop, "Stop ${activity.label}", onClick = onStop)
            }
        }
    }
}

@Composable
private fun ActivityLabel(activity: AgentActivity, mono: Boolean, maxLines: Int, modifier: Modifier = Modifier) {
    Text(
        activity.label,
        modifier = modifier,
        style = if (mono) {
            MaterialTheme.typography.bodySmall.copy(fontFamily = LocalCodeFontFamily.current)
        } else {
            MaterialTheme.typography.bodyMedium
        },
        maxLines = maxLines,
        overflow = TextOverflow.Ellipsis,
    )
}

@Composable
private fun TimeText(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

/** What ended, folded to a count so it does not push what runs out of sight. */
@Composable
private fun EndedActivitiesCard(ended: List<AgentActivity>, mono: Boolean) {
    var expanded by remember { mutableStateOf(false) }
    SheetCard {
        Column {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { expanded = !expanded }
                    .semantics { stateDescription = if (expanded) "Expanded" else "Collapsed" }
                    .sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
                    .padding(horizontal = Tokens.Space.l),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    "${ended.size} ended",
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.weight(1f),
                )
                Chevron(expanded)
            }
            if (expanded) {
                ended.take(ENDED_ROWS).forEach { EndedActivityRow(it, mono) }
                if (ended.size > ENDED_ROWS) MoreText("${ended.size - ENDED_ROWS} more")
            }
        }
    }
}

@Composable
private fun EndedActivityRow(activity: AgentActivity, mono: Boolean) {
    val (icon, tint, word) = when (activity.state) {
        AgentActivityState.FAILED -> Triple(Icons.Rounded.Error, Tokens.Tone.attention.current, "Failed")
        AgentActivityState.KILLED -> Triple(Icons.Rounded.StopCircle, MaterialTheme.colorScheme.onSurfaceVariant, "Stopped")
        AgentActivityState.RUNNING, AgentActivityState.FINISHED -> Triple(Icons.Rounded.CheckCircle, Tokens.Tone.ready.current, "Done")
    }
    Row(
        modifier = Modifier.fillMaxWidth().padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.m),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        Icon(icon, contentDescription = word, tint = tint, modifier = Modifier.size(Tokens.Icon.sm))
        ActivityLabel(activity, mono, maxLines = 2, modifier = Modifier.weight(1f))
        activity.finishedMs?.let { TimeText(RowText.elapsedTimerLabel(activity.startedMs, it)) }
    }
}

@Composable
private fun PlanCard(plan: List<PlanEntry>) {
    SheetCard {
        Column(Modifier.padding(Tokens.Space.l), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            plan.forEach { step ->
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
                    when (step.status) {
                        PlanStatus.COMPLETED ->
                            Icon(Icons.Rounded.CheckCircle, "Done", tint = Tokens.Status.done.current, modifier = Modifier.size(Tokens.Icon.sm))
                        PlanStatus.IN_PROGRESS -> WorkingOrbit(size = Tokens.Icon.sm)
                        PlanStatus.PENDING -> Icon(
                            Icons.Rounded.RadioButtonUnchecked,
                            "Pending",
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.size(Tokens.Icon.sm),
                        )
                    }
                    Text(
                        step.content,
                        style = MaterialTheme.typography.bodyMedium,
                        fontWeight = if (step.status == PlanStatus.IN_PROGRESS) FontWeight.SemiBold else null,
                        color = if (step.status == PlanStatus.COMPLETED) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.onSurface,
                        textDecoration = if (step.status == PlanStatus.COMPLETED) TextDecoration.LineThrough else null,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }
    }
}

/** A file the agent changed: its name and line counts, and its changed lines on a tap. */
@Composable
private fun ChangedFileCard(file: ChangedText) {
    var expanded by remember { mutableStateOf(false) }
    val lines = remember(file) { file.changedLines }
    val added = lines.count { it.kind == DiffLine.Kind.ADDED }
    val removed = lines.size - added
    val code = MaterialTheme.typography.bodySmall.copy(fontFamily = LocalCodeFontFamily.current)
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    SheetCard {
        Column {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button) { expanded = !expanded }
                    .semantics { stateDescription = if (expanded) "Expanded" else "Collapsed" }
                    .sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
                    .padding(horizontal = Tokens.Space.l),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
            ) {
                Text(
                    file.path.substringAfterLast('/'),
                    style = code,
                    maxLines = 1,
                    overflow = TextOverflow.MiddleEllipsis,
                    modifier = Modifier.weight(1f),
                )
                if (added > 0) Text("+$added", style = code, color = Tokens.Tone.ready.current)
                if (removed > 0) Text("−$removed", style = code, color = Tokens.Tone.attention.current)
                Chevron(expanded)
            }
            if (expanded) {
                Text(
                    file.path,
                    style = code,
                    color = muted,
                    maxLines = 1,
                    overflow = TextOverflow.StartEllipsis,
                    modifier = Modifier.padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.xs),
                )
                Column(Modifier.horizontalScroll(rememberScrollState()).padding(bottom = Tokens.Space.m)) {
                    lines.take(DIFF_LINES).forEach { line ->
                        val tone = if (line.kind == DiffLine.Kind.ADDED) Tokens.Tone.ready.current else Tokens.Tone.attention.current
                        Text(
                            "${line.mark} ${line.text}",
                            style = code,
                            softWrap = false,
                            modifier = Modifier
                                .background(tone.copy(alpha = Tokens.Opacity.tint))
                                .padding(horizontal = Tokens.Space.l),
                        )
                    }
                }
                if (lines.size > DIFF_LINES) MoreText("${lines.size - DIFF_LINES} more lines")
            }
        }
    }
}

@Composable
private fun MoreText(text: String) {
    Text(
        text,
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.m),
    )
}
