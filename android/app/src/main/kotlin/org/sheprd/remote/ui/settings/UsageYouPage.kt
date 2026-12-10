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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.material3.ExperimentalMaterial3Api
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.sheprd.model.UsageAgents
import org.sheprd.model.YouFormat
import org.sheprd.model.YouRange
import org.sheprd.model.YouSummary
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState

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

    LaunchedEffect(key, online) {
        if (online) UsageYouStore.load(fleet, key)
    }

    var pulling by remember { mutableStateOf(false) }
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
        modifier = Modifier.fillMaxSize(),
    ) {
        LazyColumn(
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item(key = "pickers") {
                Column(Modifier.padding(horizontal = 16.dp)) {
                    if (entry?.loading == true && !pulling) {
                        LinearProgressIndicator(Modifier.fillMaxWidth().padding(bottom = 8.dp))
                    }
                    UsagePickers(
                        computers = machines.map { Triple(it.computer.device, it.computer.name, isOnline(it.status)) },
                        device = device,
                        onDevice = { chosenDevice = it },
                        machines = emptyList(),
                        host = null,
                        onHost = {},
                    )
                }
            }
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
        summary.isEmpty -> padded("notice") { NoticeCard("No prompts on $computerName in the last ${range.label}.") }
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
            padded("footnote") { YouFootnote(summary.historySince) }
        }
    }
}
