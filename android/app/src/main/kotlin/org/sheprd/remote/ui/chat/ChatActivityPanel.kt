package org.sheprd.remote.ui.chat

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.async
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import org.sheprd.github.GitHubPullSummary
import org.sheprd.model.ChatPullRequest
import org.sheprd.model.ChatRail
import org.sheprd.model.Home
import org.sheprd.model.PaneKey
import org.sheprd.model.Transcript
import org.sheprd.remote.data.FleetController

/**
 * A chat's [AgentActivitySheet], its pull requests kept read while it shows.
 * Whatever leaves for another screen or the composer closes it first.
 * [scope] is the chat's, so a Stop still reports once the sheet is closed.
 */
@Composable
internal fun ChatActivityPanel(
    fleet: FleetController,
    key: PaneKey,
    transcript: Transcript,
    rail: ChatRail,
    branch: Home.PullRequest?,
    scope: CoroutineScope,
    onDismiss: () -> Unit,
    workers: List<Home.ChatRow>,
    onOpenWorker: (Home.ChatRow) -> Unit,
    onWatch: (ChatPullRequest) -> Unit,
    onOpenPullRequest: (GitHubPullSummary) -> Unit,
    onOpenLink: (String) -> Unit,
    onDraft: ((String) -> Unit)?,
    onSend: ((String) -> Unit)?,
    onProblem: (String) -> Unit,
) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val knownPulls by remember(fleet) {
        fleet.state.map { it.knownPulls }.distinctUntilChanged()
    }.collectAsState(initial = fleet.state.value.knownPulls)
    val railPicks by fleet.railPicks.collectAsState()
    val listedPulls = remember(transcript.pullRequests, branch?.url) { transcript.withPullRequest(branch?.url).pullRequests }
    LaunchedEffect(listedPulls, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.RESUMED) {
            while (true) {
                fleet.refreshMentionedPulls(listedPulls.mapNotNull { it.summary(fleet.state.value.knownPulls) })
                delay(FleetController.MENTIONED_PULLS_REFRESH_MS)
            }
        }
    }
    AgentActivitySheet(
        transcript = transcript,
        rail = rail,
        branch = branch,
        knownPulls = knownPulls,
        workers = workers,
        actions = RailActions(
            openWorker = { onDismiss(); onOpenWorker(it) },
            openPullRequest = { onDismiss(); onOpenPullRequest(it) },
            openLink = onOpenLink,
            copy = { text ->
                context.getSystemService(ClipboardManager::class.java)?.setPrimaryClip(ClipData.newPlainText("Sheprd", text))
            },
            draft = onDraft?.let { draft -> { text -> onDismiss(); draft(text) } },
            send = onSend?.let { send -> { text -> onDismiss(); send(text) } },
        ),
        picks = railPicks.of(key),
        onPick = { panel, change -> fleet.pickInRail(key, panel, change) },
        onDismiss = onDismiss,
        onWatch = { onDismiss(); onWatch(it) },
        onStopActivity = { callId ->
            scope.async { fleet.stopActivity(key, callId).also { error -> if (error != null) onProblem(error) } }.await()
        },
    )
}
