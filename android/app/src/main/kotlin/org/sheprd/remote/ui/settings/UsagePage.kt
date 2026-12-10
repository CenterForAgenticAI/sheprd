package org.sheprd.remote.ui.settings

import androidx.compose.foundation.horizontalScroll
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.sheprd.model.UsageMetric
import org.sheprd.model.UsageRange
import org.sheprd.model.UsageSummary
import org.sheprd.model.YouRange
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState

/** The Usage page's views; Limits hosts the plan limits page and You your own habits. */
enum class UsageView(val label: String, val metric: UsageMetric?) {
    COST("Cost", UsageMetric.COST),
    TOKENS("Tokens", UsageMetric.TOKENS),
    LIMITS("Limits", null),
    YOU("You", null),
}

/** Cost and token activity per computer, plan limits, and your own prompting habits. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun UsagePage(fleet: FleetController) {
    val state by fleet.state.collectAsState()
    var view by rememberSaveable { mutableStateOf(UsageView.COST) }
    var range by rememberSaveable { mutableStateOf(UsageRange.DEFAULT) }
    var youRange by rememberSaveable { mutableStateOf(YouRange.DEFAULT) }

    Column(Modifier.fillMaxSize()) {
        SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
            UsageView.entries.forEachIndexed { index, option ->
                SegmentedButton(
                    selected = view == option,
                    onClick = { view = option },
                    shape = SegmentedButtonDefaults.itemShape(index, UsageView.entries.size),
                    label = { Text(option.label, maxLines = 1) },
                )
            }
        }
        Row(
            modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (view == UsageView.YOU) {
                YouRange.entries.forEach { option ->
                    FilterChip(
                        selected = youRange == option,
                        onClick = { youRange = option },
                        label = { Text(option.label) },
                    )
                }
            } else {
                UsageRange.entries.forEach { option ->
                    FilterChip(
                        selected = range == option,
                        onClick = { range = option },
                        enabled = view != UsageView.LIMITS,
                        label = { Text(option.label) },
                    )
                }
            }
        }
        val metric = view.metric
        Box(Modifier.weight(1f)) {
            when {
                view == UsageView.LIMITS -> LimitsView(fleet)
                state.machines.isEmpty() -> Column(Modifier.padding(16.dp)) {
                    NoticeCard(
                        if (view == UsageView.YOU) {
                            "Pair a computer to see how you work with your agents."
                        } else {
                            "Pair a computer to see its token usage and estimated cost."
                        },
                    )
                }
                view == UsageView.YOU || metric == null -> UsageYouContent(fleet = fleet, range = youRange)
                else -> UsageActivityContent(fleet = fleet, metric = metric, range = range)
            }
        }
    }
}

/** The plan limits page, refreshed from the providers when pulled. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LimitsView(fleet: FleetController) {
    val scope = rememberCoroutineScope()
    var pulling by remember { mutableStateOf(false) }
    PullToRefreshBox(
        isRefreshing = pulling,
        state = rememberPullToRefreshState(),
        onRefresh = {
            pulling = true
            scope.launch {
                ProviderUsageStore.loadAll(fleet, forceRefresh = true)
                pulling = false
            }
        },
        modifier = Modifier.fillMaxSize(),
    ) {
        ProvidersUsagePage(fleet = fleet)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun UsageActivityContent(fleet: FleetController, metric: UsageMetric, range: UsageRange) {
    val state by fleet.state.collectAsState()
    val entries by UsageActivityStore.entries.collectAsState()
    val limitEntries by ProviderUsageStore.entries.collectAsState()
    val scope = rememberCoroutineScope()
    var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            delay((60_000L - System.currentTimeMillis() % 60_000L).coerceAtLeast(1_000L))
            nowMs = System.currentTimeMillis()
        }
    }

    val machines = state.machines
    fun isOnline(status: MachineLinkState) = state.demoMode || status == MachineLinkState.ONLINE
    var chosenDevice by rememberSaveable { mutableStateOf<String?>(null) }
    val machine = machines.firstOrNull { it.computer.device == chosenDevice }
        ?: machines.firstOrNull { isOnline(it.status) }
        ?: machines.first()
    val device = machine.computer.device
    val online = isOnline(machine.status)
    var host by rememberSaveable(device) { mutableStateOf<String?>(null) }
    val key = UsageActivityKey(device, range, host)
    val entry = entries[key]

    // Keep the last summary for this computer on screen while another range or host loads.
    val lastShown = remember(device) { mutableStateOf<UsageSummary?>(null) }
    val fresh = entry?.summary
    if (fresh != null && lastShown.value !== fresh) SideEffect { lastShown.value = fresh }
    val stale = fresh == null && entry?.tooOld != true && entry?.error == null
    val summary = fresh ?: lastShown.value.takeIf { stale }

    val onlineKey = machines.joinToString(",") { "${it.computer.device}:${it.status}" } + ":${state.demoMode}"
    LaunchedEffect(onlineKey) {
        if (ProviderUsageStore.needsInitialLoad(machines, state.demoMode)) ProviderUsageStore.loadAll(fleet, forceRefresh = false)
    }
    LaunchedEffect(key, online) {
        if (online) UsageActivityStore.load(fleet, key)
    }

    var pulling by remember { mutableStateOf(false) }
    PullToRefreshBox(
        isRefreshing = pulling,
        state = rememberPullToRefreshState(),
        onRefresh = {
            pulling = true
            scope.launch {
                coroutineScope {
                    launch { if (online) UsageActivityStore.load(fleet, key) }
                    launch { ProviderUsageStore.loadAll(fleet, forceRefresh = false) }
                }
                nowMs = System.currentTimeMillis()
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
                        machines = (summary ?: lastShown.value)?.machines.orEmpty().map { it.id to it.label },
                        host = host,
                        onHost = { host = it },
                    )
                }
            }
            val providers = limitEntries[device]?.usage?.takeIf { it.enabled }?.sortedProviders(nowMs).orEmpty()
            if (providers.isNotEmpty()) item(key = "limits") { LimitsStrip(providers, nowMs) }
            activityItems(
                summary = summary,
                metric = metric,
                range = range,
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

private fun LazyListScope.activityItems(
    summary: UsageSummary?,
    metric: UsageMetric,
    range: UsageRange,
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
        tooOld -> padded("notice") { NoticeCard("Update Sheprd on this computer to see token usage.") }
        summary == null && !online -> padded("notice") { NoticeCard("Offline — usage shows when $computerName is back online.") }
        summary == null && error != null -> padded("notice") { NoticeCard(error, isWarning = true) }
        summary == null && loading -> padded("notice") { NoticeCard("Reading usage on $computerName…") }
        summary == null -> Unit
        summary.isEmpty -> padded("notice") { NoticeCard("No token usage on $computerName in the last ${range.label}.") }
        else -> {
            if (error != null) padded("error") { NoticeCard("Refresh failed: $error", isWarning = true) }
            padded("headline") { HeadlineCard(summary, metric, range) }
            padded("chart") { UsageCard { UsageStackedBarChart(summary, metric) } }
            padded("providers") { ProvidersList(summary.agents, metric) }
            padded("totals") { TotalsGrid(summary) }
            padded("cost-types") { CostByTypeCard(summary) }
            padded("models") { ShareListCard("Models", summary.models.take(5), metric, colorByAgent = true) }
            padded("machines") { ShareListCard("Machines", summary.hosts, metric) }
            padded("projects") { ShareListCard("Projects", summary.projects, metric) }
            padded("sessions") { SessionsCard(summary.sessions) }
            padded("footnote") { UsageFootnote() }
        }
    }
}

/** The computer picker, and the fleet machine filter inside that computer's summary. */
@Composable
internal fun UsagePickers(
    computers: List<Triple<String, String, Boolean>>,
    device: String,
    onDevice: (String) -> Unit,
    machines: List<Pair<String, String>>,
    host: String?,
    onHost: (String?) -> Unit,
) {
    if (computers.size <= 1 && machines.size <= 1 && host == null) return
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        if (computers.size > 1) {
            PickerChip(
                label = computers.firstOrNull { it.first == device }?.second ?: "Computer",
                options = computers.map { (id, name, online) -> Triple(id, if (online) name else "$name (offline)", online) },
                onPick = { it?.let(onDevice) },
            )
        }
        if (machines.size > 1 || host != null) {
            PickerChip(
                label = machines.firstOrNull { it.first == host }?.second ?: if (host == null) "All machines" else "Machine",
                options = listOf(Triple(null, "All machines", true)) + machines.map { Triple(it.first, it.second, true) },
                onPick = onHost,
            )
        }
    }
}

@Composable
private fun PickerChip(label: String, options: List<Triple<String?, String, Boolean>>, onPick: (String?) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        FilterChip(
            selected = false,
            onClick = { open = true },
            label = { Text(label, maxLines = 1) },
            trailingIcon = { Icon(Icons.Default.ArrowDropDown, contentDescription = null) },
        )
        DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
            options.forEach { (id, name, enabled) ->
                DropdownMenuItem(
                    text = { Text(name) },
                    enabled = enabled,
                    onClick = {
                        open = false
                        onPick(id)
                    },
                )
            }
        }
    }
}
