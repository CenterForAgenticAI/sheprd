package org.sheprd.remote.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.layout.Row
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.sheprd.model.UsageAgents
import org.sheprd.model.YouFormat
import org.sheprd.model.YouRange
import org.sheprd.model.YouSummary
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState

/** How often the You page reads its summary again while it is on screen. */
private const val REFRESH_MS = 60_000L

/** The You page: how you work with your agents on one computer. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun UsageYouContent(fleet: FleetController, range: YouRange) {
    val state by fleet.state.collectAsState()
    val entries by UsageYouStore.entries.collectAsState()
    val scope = rememberCoroutineScope()

    val machines = state.machines
    fun isOnline(status: MachineLinkState) = state.demoMode || status == MachineLinkState.ONLINE
    var chosenDevice by rememberSaveable { mutableStateOf<String?>(null) }
    val machine = machines.firstOrNull { it.computer.device == chosenDevice }
        ?: machines.firstOrNull { isOnline(it.status) }
        ?: machines.first()
    val device = machine.computer.device
    val online = isOnline(machine.status)
    val key = UsageYouKey(device, range)
    val entry = entries[key]

    // Keep the last summary for this computer on screen while another range loads.
    val lastShown = remember(device) { mutableStateOf<YouSummary?>(null) }
    val fresh = entry?.summary
    if (fresh != null && lastShown.value !== fresh) SideEffect { lastShown.value = fresh }
    val stale = fresh == null && entry?.tooOld != true && entry?.error == null
    val summary = fresh ?: lastShown.value.takeIf { stale }

    // Read now, then once a minute while this page is shown and the app is in the foreground;
    // the store keeps the current summary on screen during each read.
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(key, online, lifecycle) {
        if (!online) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                UsageYouStore.load(fleet, key)
                delay(REFRESH_MS)
            }
        }
    }

    val context = LocalContext.current
    var sharing by remember { mutableStateOf(false) }
    var shareMessage by remember { mutableStateOf<String?>(null) }
    // Set once this computer answers 404 for the card: it can show the page but not draw the card.
    var cardMissing by rememberSaveable(device) { mutableStateOf(false) }
    LaunchedEffect(shareMessage) {
        if (shareMessage != null) {
            delay(5_000)
            shareMessage = null
        }
    }
    val canShare = fresh != null && !fresh.isEmpty && online && !sharing && !cardMissing && entry?.tooOld != true

    var pulling by remember { mutableStateOf(false) }
    Column(Modifier.fillMaxSize()) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Box(Modifier.weight(1f)) {
                    UsagePickers(
                        computers = machines.map { Triple(it.computer.device, it.computer.name, isOnline(it.status)) },
                        device = device,
                        onDevice = { chosenDevice = it },
                        machines = emptyList(),
                        host = null,
                        onHost = {},
                        offersAll = false,
                    )
                }
                if (entry?.tooOld != true) {
                    ShareOnXButton(
                        sharing = sharing,
                        enabled = canShare,
                        onClick = {
                            val shown = fresh
                            if (sharing || shown == null) return@ShareOnXButton
                            sharing = true
                            shareMessage = null
                            scope.launch {
                                when (val failure = shareYouCard(context, fleet, device, range, shown)) {
                                    null -> Unit
                                    YouShareFailure.TooOld -> cardMissing = true
                                    is YouShareFailure.Failed -> shareMessage = "Couldn't share: ${failure.message}"
                                }
                                sharing = false
                            }
                        },
                    )
                }
            }
            val note = shareMessage ?: if (cardMissing) "Update Sheprd on this computer to share this card." else null
            if (note != null) {
                Text(
                    note,
                    style = MaterialTheme.typography.labelMedium,
                    color = if (shareMessage != null) WarningOrange else MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            // The minute-by-minute reads stay quiet; show progress only while nothing for this range is on screen yet.
            if (entry?.loading == true && fresh == null && !pulling) LinearProgressIndicator(Modifier.fillMaxWidth())
        }
        PullToRefreshBox(
            isRefreshing = pulling,
            state = rememberPullToRefreshState(),
            onRefresh = {
                pulling = true
                scope.launch {
                    if (online) UsageYouStore.load(fleet, key)
                    pulling = false
                }
            },
            modifier = Modifier.fillMaxWidth().weight(1f),
        ) {
            LazyColumn(
                modifier = Modifier.fillMaxSize(),
                contentPadding = PaddingValues(vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                youItems(
                    summary = summary,
                    range = YouRange.of(summary?.range.orEmpty()) ?: range,
                    computerName = machine.computer.name,
                    online = online,
                    tooOld = entry?.tooOld == true,
                    error = entry?.error,
                    loading = entry == null || entry.loading,
                    dimmed = fresh == null && summary != null,
                )
                item(key = "bottom") { Spacer(Modifier.height(48.dp)) }
            }
        }
    }
}

private fun LazyListScope.youItems(
    summary: YouSummary?,
    range: YouRange,
    computerName: String,
    online: Boolean,
    tooOld: Boolean,
    error: String?,
    loading: Boolean,
    dimmed: Boolean,
) {
    fun padded(key: String, content: @Composable () -> Unit) = item(key = key) {
        Box(Modifier.padding(horizontal = 16.dp).alpha(if (dimmed) 0.6f else 1f)) { content() }
    }
    when {
        tooOld -> padded("notice") { NoticeCard("Update Sheprd on this computer to see this page.") }
        summary == null && !online -> padded("notice") { NoticeCard("Offline — this page shows when $computerName is back online.") }
        summary == null && error != null -> padded("notice") { NoticeCard(error, isWarning = true) }
        summary == null && loading -> padded("notice") { NoticeCard("Reading your prompts on $computerName…") }
        summary == null -> Unit
        // The app's own counts don't come from prompts, so they show without any.
        summary.isEmpty -> {
            padded("notice") { NoticeCard("No prompts on $computerName in the last ${range.label}.") }
            if (summary.app.since != null) {
                padded("app") { YouAppCard(summary.app) }
                padded("commands") {
                    YouBarList("Commands you run most", summary.app.commands.map { YouBarRow(YouFormat.commandName(it.name), it.count) })
                }
            }
        }
        else -> {
            if (error != null) padded("error") { NoticeCard("Refresh failed: $error", isWarning = true) }
            padded("headline") { YouHeadlineTiles(summary, range) }
            padded("hours-per-day") { UsageCard("Hours per day") { YouHoursPerDayChart(summary) } }
            padded("when") { UsageCard("When you prompt") { YouHourHistogram(summary) } }
            if (range.showsHeatmap && summary.days.isNotEmpty()) {
                padded("every-day") { UsageCard("Every day") { YouHeatmap(summary) } }
            }
            padded("prompts") { YouPromptsCard(summary) }
            padded("app") { YouAppCard(summary.app) }
            padded("devices") {
                YouBarList("Where you prompted from", summary.devices.map { YouBarRow(YouFormat.deviceName(it.label), it.count, deviceKind = it.label) })
            }
            padded("agents") {
                YouBarList("Agents", summary.agents.map { YouBarRow(UsageAgents.displayName(it.label), it.count, agent = it.label) })
            }
            padded("models") { YouBarList("Models", summary.models.map { YouBarRow(it.label, it.count) }) }
            padded("projects") {
                YouBarList(
                    "Projects by agent hours",
                    summary.projects.map { YouBarRow(it.label, it.count, valueText = YouFormat.duration(it.count)) },
                    agentsColored = true,
                )
            }
            padded("commands") {
                YouBarList("Commands you run most", summary.app.commands.map { YouBarRow(YouFormat.commandName(it.name), it.count) })
            }
            padded("footnote") { YouFootnote(summary) }
        }
    }
}

/** "Share on X": shows a spinner the moment it is tapped while the card is fetched. */
@Composable
private fun ShareOnXButton(sharing: Boolean, enabled: Boolean, onClick: () -> Unit) {
    FilledTonalButton(onClick = onClick, enabled = enabled || sharing) {
        if (sharing) {
            CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
        } else {
            Icon(Icons.Default.Share, contentDescription = null, modifier = Modifier.size(18.dp))
        }
        Spacer(Modifier.width(8.dp))
        Text(if (sharing) "Preparing…" else "Share on X")
    }
}
