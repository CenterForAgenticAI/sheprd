package org.sheprd.remote.ui.settings

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.sheprd.model.ProviderAccount
import org.sheprd.model.ProviderAccounts
import org.sheprd.model.ProviderHealthStatus
import org.sheprd.model.ProviderReading
import org.sheprd.model.ProviderUsage
import org.sheprd.model.ProviderUsageSummary
import org.sheprd.model.UsageBalance
import org.sheprd.model.UsageSeverity
import org.sheprd.model.UsageWindow
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.net.RemoteStatusException

data class ComputerUsageEntry(
    val usage: ProviderUsage? = null,
    val tooOld: Boolean = false,
    val error: String? = null,
    val loading: Boolean = false,
)

/**
 * Shared provider usage cache retained across Settings hub and LLM Providers
 * page so the Settings hub row shows connected/overusing counts on first visit
 * without requiring the user to open LLM Providers first.
 */
object ProviderUsageStore {
    private val _entries = MutableStateFlow<Map<String, ComputerUsageEntry>>(emptyMap())
    val entries: StateFlow<Map<String, ComputerUsageEntry>> = _entries.asStateFlow()

    private val _refreshing = MutableStateFlow(false)
    val refreshing: StateFlow<Boolean> = _refreshing.asStateFlow()

    fun summary(machines: List<MachineState>, nowMs: Long = System.currentTimeMillis()): ProviderUsageSummary {
        val current = _entries.value
        val snapshots = machines.mapNotNull { current[it.computer.device]?.usage }
        return ProviderUsageSummary.of(snapshots, nowMs)
    }

    fun needsInitialLoad(machines: List<MachineState>, demoMode: Boolean): Boolean {
        val current = _entries.value
        return machines.any { machine ->
            val online = demoMode || machine.status == MachineLinkState.ONLINE
            val entry = current[machine.computer.device]
            online && entry?.usage == null && entry?.tooOld != true && entry?.error == null
        }
    }

    suspend fun loadAll(fleet: FleetController, forceRefresh: Boolean) {
        if (!_refreshing.compareAndSet(expect = false, update = true)) return
        val state = fleet.state.value
        val onlineDevices = state.machines.filter {
            state.demoMode || it.status == MachineLinkState.ONLINE
        }.map { it.computer.device }
        if (onlineDevices.isEmpty()) {
            _refreshing.value = false
            return
        }
        try {
            _entries.update { current ->
                current.toMutableMap().apply {
                    for (device in onlineDevices) {
                        val prev = this[device] ?: ComputerUsageEntry()
                        this[device] = prev.copy(loading = true, error = null)
                    }
                }
            }

            suspend fun fetchOne(device: String, force: Boolean): Pair<String, ComputerUsageEntry> {
                val prev = _entries.value[device] ?: ComputerUsageEntry()
                val res = fleet.loadProviderUsage(device, forceRefresh = force)
                return device to res.fold(
                    onSuccess = { prev.copy(usage = it, tooOld = false, error = null, loading = false) },
                    onFailure = { err ->
                        if (err is RemoteStatusException && err.statusCode == 404) {
                            prev.copy(tooOld = true, error = null, loading = false)
                        } else {
                            prev.copy(error = err.message ?: "Could not load usage", loading = false)
                        }
                    },
                )
            }

            val firstPass = coroutineScope {
                onlineDevices.map { device -> async { fetchOne(device, forceRefresh) } }.awaitAll()
            }
            _entries.update { it + firstPass }

            if (forceRefresh) {
                for (attempt in 0 until 5) {
                    val busyDevices = onlineDevices.filter { _entries.value[it]?.usage?.busy == true }
                    if (busyDevices.isEmpty()) break
                    delay(2000L)
                    val nextPass = coroutineScope {
                        busyDevices.map { device -> async { fetchOne(device, false) } }.awaitAll()
                    }
                    _entries.update { it + nextPass }
                }
            }
        } finally {
            _entries.update { current ->
                current.toMutableMap().apply {
                    for (device in onlineDevices) {
                        val entry = this[device]
                        if (entry != null && entry.loading) {
                            this[device] = entry.copy(loading = false)
                        }
                    }
                }
            }
            _refreshing.value = false
        }
    }
}

internal val WarningOrange = Color(0xFFE68A00)
private val CriticalRed = Color(0xFFD93025)
private val HealthyGreen = Color(0xFF1E8E3E)

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ProvidersUsagePage(
    fleet: FleetController,
) {
    val state by fleet.state.collectAsState()
    val entries by ProviderUsageStore.entries.collectAsState()
    val refreshing by ProviderUsageStore.refreshing.collectAsState()
    val scope = rememberCoroutineScope()
    var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }

    // Minute clock so reset countdowns and overusing pace stay live while open.
    LaunchedEffect(Unit) {
        while (true) {
            val waitMs = 60_000L - (System.currentTimeMillis() % 60_000L)
            delay(waitMs.coerceAtLeast(1_000L))
            nowMs = System.currentTimeMillis()
        }
    }

    val onlineKey = state.machines.joinToString(",") { "${it.computer.device}:${it.status}" } + ":${state.demoMode}"
    LaunchedEffect(onlineKey) {
        ProviderUsageStore.loadAll(fleet, forceRefresh = false)
        nowMs = System.currentTimeMillis()
    }

    ProvidersUsageContent(
        machines = state.machines,
        demoMode = state.demoMode,
        entries = entries,
        refreshing = refreshing,
        nowMs = nowMs,
        onRefresh = {
            scope.launch {
                ProviderUsageStore.loadAll(fleet, forceRefresh = true)
                nowMs = System.currentTimeMillis()
            }
        },
    )
}

/** The LLM Providers list for already-loaded [entries], without loading anything itself. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun ProvidersUsageContent(
    machines: List<MachineState>,
    demoMode: Boolean,
    entries: Map<String, ComputerUsageEntry>,
    refreshing: Boolean,
    nowMs: Long,
    onRefresh: () -> Unit,
) {
    var onlyOverusing by remember { mutableStateOf(false) }
    val snapshots = remember(entries, machines) {
        machines.mapNotNull { entries[it.computer.device]?.usage }
    }
    val accounts = remember(entries, machines) {
        ProviderAccounts.merge(machines.map { entries[it.computer.device]?.usage })
    }
    val summary = remember(snapshots, nowMs) {
        ProviderUsageSummary.of(snapshots, nowMs)
    }

    LaunchedEffect(summary.overusing) {
        if (summary.overusing == 0 && onlyOverusing) {
            onlyOverusing = false
        }
    }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        if (machines.isEmpty()) {
            item {
                Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text("No Computers Paired", style = MaterialTheme.typography.titleMedium)
                        Text(
                            "Pair a computer to see its connected LLM providers and daily/weekly usage.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
            return@LazyColumn
        }

        item {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (summary.connected > 0) {
                    UsageSummaryTile(
                        dot = HealthyGreen,
                        value = "${summary.connected}",
                        label = "Connected",
                        modifier = Modifier.weight(1f),
                    )
                    UsageSummaryTile(
                        dot = if (summary.overusing > 0) WarningOrange else MaterialTheme.colorScheme.outline,
                        value = "${summary.overusing}",
                        label = "Overusing",
                        valueColor = if (summary.overusing > 0) WarningOrange else MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier.weight(1f),
                    )
                    val highest = summary.highestUsedPercent
                    val highSev = highest?.let { UsageSeverity.of(it.toDouble()) } ?: UsageSeverity.NORMAL
                    val highColor = severityColor(highSev, MaterialTheme.colorScheme.primary)
                    UsageSummaryTile(
                        dot = highColor,
                        value = highest?.let { "$it%" } ?: "—",
                        label = "Highest",
                        valueColor = if (highSev == UsageSeverity.NORMAL) MaterialTheme.colorScheme.onSurface else highColor,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        }

        item {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if ((summary.overusing > 0 && summary.connected > summary.overusing) || onlyOverusing) {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(
                            selected = !onlyOverusing,
                            onClick = { onlyOverusing = false },
                            label = { Text("All") },
                        )
                        FilterChip(
                            selected = onlyOverusing,
                            onClick = { onlyOverusing = true },
                            label = { Text("Overusing (${summary.overusing})") },
                        )
                    }
                } else {
                    Spacer(Modifier.size(1.dp))
                }
                FilledTonalButton(
                    enabled = !refreshing,
                    onClick = onRefresh,
                ) {
                    if (refreshing) {
                        CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                        Spacer(Modifier.size(8.dp))
                        Text("Refreshing…")
                    } else {
                        Icon(Icons.Default.Refresh, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.size(6.dp))
                        Text("Refresh")
                    }
                }
            }
        }

        accountNotices(machines, entries, demoMode).forEach { notice ->
            item { NoticeCard(notice.text, isWarning = notice.warning) }
        }

        val sorted = ProviderAccounts.sorted(accounts, nowMs)
        val shown = if (onlyOverusing) sorted.filter { it.reading.isOverusing(nowMs) } else sorted
        if (shown.isEmpty()) {
            item {
                if (entries.values.any { it.loading }) {
                    Card(
                        modifier = Modifier.fillMaxWidth(),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(16.dp),
                            horizontalArrangement = Arrangement.Center,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp)
                            Spacer(Modifier.size(10.dp))
                            Text("Reading providers…", style = MaterialTheme.typography.bodySmall)
                        }
                    }
                } else if (snapshots.isNotEmpty()) {
                    NoticeCard(
                        if (sorted.isEmpty()) "No connected LLM accounts found."
                        else "No accounts are currently overusing.",
                    )
                }
            }
        } else {
            shown.forEach { account ->
                item {
                    ProviderUsageCard(
                        reading = account.reading,
                        computerName = machines.getOrNull(account.computers.first())?.computer?.name.orEmpty(),
                        nowMs = nowMs,
                    )
                }
            }
        }

        if (snapshots.isNotEmpty()) {
            item {
                Text(
                    updatedText(oldestShownUpdate(accounts, machines, entries), snapshots.any { it.busy }, nowMs),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = 4.dp),
                )
            }
        }

        item { Spacer(Modifier.height(48.dp)) }
    }
}

@Composable
private fun UsageSummaryTile(
    dot: Color,
    value: String,
    label: String,
    modifier: Modifier = Modifier,
    valueColor: Color = MaterialTheme.colorScheme.onSurface,
) {
    Card(
        modifier = modifier,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(Modifier.padding(horizontal = 12.dp, vertical = 10.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Box(Modifier.size(7.dp).background(dot, CircleShape))
                Text(value, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold, color = valueColor)
            }
            Text(label, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/**
 * When the oldest reading behind the listed accounts was taken, so a stale
 * computer's accounts never look as fresh as another computer's.
 */
private fun oldestShownUpdate(
    accounts: List<ProviderAccount>,
    machines: List<MachineState>,
    entries: Map<String, ComputerUsageEntry>,
): Long? = accounts.mapNotNull { account ->
    machines.getOrNull(account.computers.first())?.let { entries[it.computer.device]?.usage?.updatedMs }
}.minOrNull()

private data class AccountNotice(val text: String, val warning: Boolean = false)

/** Problems reading a computer's accounts; the accounts themselves list without their computer. */
private fun accountNotices(
    machines: List<MachineState>,
    entries: Map<String, ComputerUsageEntry>,
    demoMode: Boolean,
): List<AccountNotice> = machines.flatMap { machine ->
    val name = machine.computer.name
    val entry = entries[machine.computer.device]
    val usage = entry?.usage
    val online = demoMode || machine.status == MachineLinkState.ONLINE
    when {
        entry?.tooOld == true -> listOf(AccountNotice("Update Sheprd on $name to see its LLM accounts."))
        usage != null -> listOfNotNull(
            entry.error?.let { AccountNotice("Refresh failed on $name: $it", warning = true) },
            if (!usage.enabled) AccountNotice("Plan usage is turned off on $name. Turn on Usage in Sheprd Settings there.") else null,
            usage.error?.takeIf { usage.enabled }?.let { AccountNotice("$name: $it", warning = true) },
            if (!online) AccountNotice("$name is offline; its accounts show their last reading.") else null,
        )
        entry?.loading == true -> emptyList()
        entry?.error != null -> listOf(AccountNotice("Could not read $name: ${entry.error}", warning = true))
        !online -> listOf(AccountNotice("$name is offline; its accounts show when it is back."))
        else -> emptyList()
    }
}

@Composable
internal fun NoticeCard(text: String, isWarning: Boolean = false) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Text(
            text = text,
            style = MaterialTheme.typography.bodySmall,
            color = if (isWarning) WarningOrange else MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(14.dp),
        )
    }
}

@Composable
private fun ProviderUsageCard(
    reading: ProviderReading,
    computerName: String,
    nowMs: Long,
) {
    val context = LocalContext.current
    val status = reading.status(nowMs)
    val statusTint = statusColor(status, MaterialTheme.colorScheme.onSurfaceVariant)
    val plan = reading.plan?.takeIf { it.isNotBlank() }
    val email = reading.email?.takeIf { it.isNotBlank() }

    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.Top,
            ) {
                Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        Box(Modifier.size(8.dp).background(statusTint, CircleShape))
                        Text(reading.name, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.SemiBold)
                    }
                    email?.let {
                        Text(it, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurface)
                    }
                    plan?.let {
                        Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                Box(
                    modifier = Modifier
                        .background(statusTint.copy(alpha = 0.14f), RoundedCornerShape(999.dp))
                        .padding(horizontal = 8.dp, vertical = 3.dp),
                ) {
                    Text(status.label, style = MaterialTheme.typography.labelSmall, fontWeight = FontWeight.SemiBold, color = statusTint)
                }
            }

            if (reading.accessNeeded) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Default.Lock, contentDescription = null, modifier = Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(
                        "Allow Keychain access for ${reading.name} in Sheprd on $computerName to read usage.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            reading.error?.let { err ->
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Default.Warning, contentDescription = null, modifier = Modifier.size(14.dp), tint = WarningOrange)
                    Text(err, style = MaterialTheme.typography.bodySmall, color = WarningOrange)
                }
            }

            reading.windows.forEach { window ->
                UsageWindowBlock(window = window, nowMs = nowMs)
            }

            if (reading.balances.isNotEmpty()) {
                if (reading.windows.isNotEmpty()) HorizontalDivider()
                reading.balances.forEach { balance ->
                    UsageBalanceBlock(balance = balance)
                }
            }

            if (reading.dashboardUrl != null || reading.statusUrl != null) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    reading.dashboardUrl?.let { url ->
                        TextButton(
                            onClick = { runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } },
                            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
                        ) { Text("Dashboard") }
                    }
                    reading.statusUrl?.let { url ->
                        TextButton(
                            onClick = { runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url))) } },
                            contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp),
                        ) { Text("Status") }
                    }
                }
            }
        }
    }
}

@Composable
private fun UsageWindowBlock(window: UsageWindow, nowMs: Long) {
    val pace = window.pace(nowMs)
    val overusing = window.isOverusing(nowMs)
    val barColor = windowBarColor(window, nowMs, MaterialTheme.colorScheme.primary)

    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(window.label, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
                Text("${window.percentUsed}% used", style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.SemiBold, color = barColor)
            }
            window.resetsInSeconds(nowMs)?.takeIf { it > 0.0 }?.let { left ->
                Text(
                    "Resets in ${UsageWindow.countdown(left)}",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }

        UsageMeterBar(
            fillPercent = window.clampedUsedPercent,
            paceMarkerPercent = pace?.expectedPercent,
            fillColor = barColor,
        )

        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            val paceLine = pace?.describe(window.clampedUsedPercent) ?: "${window.percentLeft}% left"
            Text(
                paceLine,
                style = MaterialTheme.typography.labelSmall,
                color = if (pace != null && overusing) barColor else MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (pace != null) {
                Text(
                    "${window.percentLeft}% left",
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun UsageBalanceBlock(balance: UsageBalance) {
    val primary = MaterialTheme.colorScheme.primary
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            Text(balance.label, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(balance.text, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.SemiBold)
        }
        balance.remainingPercent?.let { remaining ->
            val used = 100.0 - remaining.coerceIn(0.0, 100.0)
            UsageMeterBar(
                fillPercent = remaining.coerceIn(0.0, 100.0),
                paceMarkerPercent = null,
                fillColor = severityColor(UsageSeverity.of(used), primary),
            )
        }
    }
}

@Composable
internal fun UsageMeterBar(
    fillPercent: Double,
    paceMarkerPercent: Double?,
    fillColor: Color,
) {
    val trackColor = MaterialTheme.colorScheme.surfaceVariant
    val markerColor = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.85f)
    Canvas(modifier = Modifier.fillMaxWidth().height(12.dp)) {
        val barHeight = 6.dp.toPx()
        val barTop = (size.height - barHeight) / 2f
        val radius = CornerRadius(barHeight / 2f, barHeight / 2f)
        drawRoundRect(
            color = trackColor,
            topLeft = Offset(0f, barTop),
            size = Size(size.width, barHeight),
            cornerRadius = radius,
        )
        val fillFrac = (fillPercent.coerceIn(0.0, 100.0) / 100.0).toFloat()
        if (fillFrac > 0f) {
            val fillWidth = (size.width * fillFrac).coerceAtLeast(barHeight)
            drawRoundRect(
                color = fillColor,
                topLeft = Offset(0f, barTop),
                size = Size(fillWidth.coerceAtMost(size.width), barHeight),
                cornerRadius = radius,
            )
        }
        if (paceMarkerPercent != null) {
            val markerFrac = (paceMarkerPercent.coerceIn(0.0, 100.0) / 100.0).toFloat()
            val markerWidth = 2.dp.toPx()
            val x = (size.width * markerFrac - markerWidth / 2f).coerceIn(0f, size.width - markerWidth)
            drawRect(
                color = markerColor,
                topLeft = Offset(x, 1.dp.toPx()),
                size = Size(markerWidth, size.height - 2.dp.toPx()),
            )
        }
    }
}

/** A limit window's meter color: red or orange as it fills, orange while overusing its pace. */
internal fun windowBarColor(window: UsageWindow, nowMs: Long, normal: Color): Color = when (window.severity) {
    UsageSeverity.CRITICAL -> CriticalRed
    UsageSeverity.WARNING -> WarningOrange
    UsageSeverity.NORMAL -> if (window.isOverusing(nowMs)) WarningOrange else normal
}

private fun severityColor(severity: UsageSeverity, normal: Color): Color = when (severity) {
    UsageSeverity.NORMAL -> normal
    UsageSeverity.WARNING -> WarningOrange
    UsageSeverity.CRITICAL -> CriticalRed
}

private fun statusColor(status: ProviderHealthStatus, muted: Color): Color = when (status) {
    ProviderHealthStatus.HEALTHY -> HealthyGreen
    ProviderHealthStatus.HIGH -> WarningOrange
    ProviderHealthStatus.OVERUSING -> WarningOrange
    ProviderHealthStatus.RAN_OUT -> CriticalRed
    ProviderHealthStatus.KEYCHAIN_NEEDED -> muted
    ProviderHealthStatus.ERROR -> WarningOrange
}

private fun updatedText(updatedMs: Long?, busy: Boolean, nowMs: Long): String {
    if (busy) return "Updating…"
    if (updatedMs == null) return "Not updated yet"
    val elapsedSec = ((nowMs - updatedMs).coerceAtLeast(0L)) / 1000.0
    if (elapsedSec < 60.0) return "Updated just now"
    return "Updated ${UsageWindow.countdown(elapsedSec - (elapsedSec % 60.0))} ago"
}
