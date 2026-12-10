package org.sheprd.remote.ui.account

import androidx.compose.foundation.background
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Undo
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.BrightnessAuto
import androidx.compose.material.icons.rounded.DarkMode
import androidx.compose.material.icons.rounded.DoneAll
import androidx.compose.material.icons.rounded.LightMode
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.serialization.builtins.ListSerializer
import kotlinx.serialization.builtins.MapSerializer
import kotlinx.serialization.builtins.serializer
import org.sheprd.model.AppAppearance
import org.sheprd.model.ProviderReading
import org.sheprd.model.UsageSeverity
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.system.LiveSyncService
import org.sheprd.remote.ui.components.jsonSaver
import org.sheprd.remote.ui.design.AccountAvatar
import org.sheprd.remote.ui.design.AccountPerson
import org.sheprd.remote.ui.design.AgentIcon
import org.sheprd.remote.ui.design.AgentIconSize
import org.sheprd.remote.ui.design.IconCircleButton
import org.sheprd.remote.ui.design.LocalIsDarkTheme
import org.sheprd.remote.ui.design.QuickTile
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsExpressiveGroup
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current
import org.sheprd.remote.ui.design.settingsPositionFor
import org.sheprd.remote.ui.settings.ProviderUsageStore
import org.sheprd.remote.ui.settings.SettingsFormatting
import org.sheprd.remote.ui.settings.SettingsHubActions
import org.sheprd.remote.ui.settings.SettingsPage
import org.sheprd.remote.ui.settings.rememberSettingsHubModel
import org.sheprd.remote.ui.settings.settingsDemoBanner
import org.sheprd.remote.ui.settings.settingsPushAlert
import org.sheprd.remote.ui.settings.settingsSections

/** Where the account sheet leads; each closes it first. */
internal class AccountSheetActions(
    val onPair: () -> Unit,
    val onOpenComputer: (String) -> Unit,
    val onOpenSettings: (SettingsPage) -> Unit,
)

/** Panes by computer. */
private val ClearedPanes = MapSerializer(String.serializer(), ListSerializer(String.serializer()))

/**
 * What the avatar opens, and Settings on a phone. Half open, it shows what is
 * looked at and switched often; scrolling on raises it into every setting.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AccountSheet(
    fleet: FleetController,
    person: AccountPerson?,
    listState: LazyListState,
    startsExpanded: Boolean,
    onDismiss: () -> Unit,
    actions: AccountSheetActions,
) {
    val hub = rememberSettingsHubModel(fleet)
    val usage by ProviderUsageStore.entries.collectAsState()
    val machines = hub.state.machines
    val nowMs = remember(usage, machines) { System.currentTimeMillis() }
    val accounts = remember(usage, machines) {
        tightestAccounts(machines.mapNotNull { usage[it.computer.device]?.usage }, nowMs)
    }
    // What Mark all read cleared, to undo it: kept here, as its tile leaves the list when scrolled away.
    var cleared by rememberSaveable(stateSaver = jsonSaver(ClearedPanes)) { mutableStateOf(emptyMap()) }
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = startsExpanded)
    val scope = rememberCoroutineScope()
    // Slides away before the screen it leads to comes in.
    fun leaving(action: () -> Unit) {
        scope.launch { sheet.hide() }.invokeOnCompletion {
            onDismiss()
            action()
        }
    }
    val hubActions = SettingsHubActions(
        onNavigate = { page -> leaving { actions.onOpenSettings(page) } },
        onUpdate = { change -> scope.launch { fleet.repository.updateSettings(change) } },
        onOpenPair = { leaving(actions.onPair) },
        onExitDemo = { leaving { fleet.exitDemo() } },
    )
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheet) {
        SheetSystemBars()
        LazyColumn(
            state = listState,
            // Full height whatever it holds, so half open always leaves more to scroll to.
            modifier = Modifier.fillMaxSize(),
            contentPadding = PaddingValues(start = Tokens.Space.xl, end = Tokens.Space.xl, bottom = Tokens.Space.xxxl),
            verticalArrangement = Arrangement.spacedBy(2.dp),
        ) {
            item(key = "account") {
                AccountHeader(
                    person,
                    machines,
                    onPair = { leaving(actions.onPair) },
                    onComputers = { hubActions.onNavigate(SettingsPage.COMPUTERS) },
                )
            }
            settingsPushAlert(hub, hubActions)
            item(key = "computers") {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(bottom = Tokens.Space.m).horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
                ) {
                    machines.forEach { machine ->
                        ComputerCard(machine) { leaving { actions.onOpenComputer(machine.computer.device) } }
                    }
                }
            }
            item(key = "quick") {
                QuickTiles(fleet, hub.state, hub.settings, cleared, onCleared = { cleared = it }, onUpdate = hubActions.onUpdate)
            }
            if (accounts.isNotEmpty()) {
                item(key = "usage") {
                    SettingsExpressiveGroup {
                        accounts.forEachIndexed { index, reading ->
                            UsageRow(reading, nowMs, settingsPositionFor(index, accounts.size)) {
                                leaving { actions.onOpenSettings(SettingsPage.PROVIDERS) }
                            }
                        }
                    }
                }
            }
            settingsSections(hub, hubActions)
            settingsDemoBanner(hub, hubActions)
        }
    }
}

/** The sheet's window has system bars of its own, which follow the system's appearance, not the app's, unless told. */
@Composable
internal fun SheetSystemBars() {
    val dark = LocalIsDarkTheme.current
    val view = LocalView.current
    LaunchedEffect(view, dark) {
        val window = (view.parent as? DialogWindowProvider)?.window ?: return@LaunchedEffect
        WindowCompat.getInsetsController(window, view).run {
            isAppearanceLightStatusBars = !dark
            isAppearanceLightNavigationBars = !dark
        }
    }
}

/**
 * The avatar, who it is, how the computers stand, and Pair. When the avatar's
 * exclamation mark shows, the line under the name says why, and a tap on
 * either opens Computers, where each says what it needs.
 */
@Composable
private fun AccountHeader(person: AccountPerson?, machines: List<MachineState>, onPair: () -> Unit, onComputers: () -> Unit) {
    val trouble = troubleLine(machines)
    Row(
        modifier = Modifier.padding(bottom = Tokens.Space.l),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
    ) {
        Row(
            modifier = Modifier
                .weight(1f)
                .clip(RoundedCornerShape(Tokens.Radius.md))
                .clickable(onClickLabel = "Open Computers", role = Role.Button, onClick = onComputers),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
        ) {
            AccountAvatar(person, accountLink(machines), size = 48.dp)
            Column(Modifier.weight(1f)) {
                Text(
                    person?.login ?: "Your computers",
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (trouble == null) {
                    Text(
                        SettingsFormatting.computersSummary(machines),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else {
                    Text(
                        buildAnnotatedString {
                            append(if (machines.size == 1) "1 paired · " else "${machines.size} paired · ")
                            withStyle(SpanStyle(color = Tokens.Tone.held.current)) { append("$trouble ›") }
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        IconCircleButton(Icons.Rounded.QrCodeScanner, "Pair computer", onClick = onPair)
    }
}

/** What is done or switched often, each answering in place. */
@Composable
private fun QuickTiles(
    fleet: FleetController,
    state: FleetUiState,
    settings: UserSettings,
    cleared: Map<String, List<String>>,
    onCleared: (Map<String, List<String>>) -> Unit,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
) {
    val context = LocalContext.current
    val unread = remember(state.chatItems, state.agentTerminals) { unreadPanes(state) }
    val unreadCount = unread.values.sumOf { it.size }
    val clearedCount = cleared.values.sumOf { it.size }
    // A retry can settle before its Connecting state shows, so the tile holds it a moment.
    var reconnects by remember { mutableIntStateOf(0) }
    var reconnecting by remember { mutableStateOf(false) }
    LaunchedEffect(reconnects) {
        if (reconnects == 0) return@LaunchedEffect
        delay(1_200)
        reconnecting = false
    }
    val online = state.machines.count { it.presentedStatus == MachineLinkState.ONLINE }
    val connecting = reconnecting || state.machines.any { it.presentedStatus == MachineLinkState.CONNECTING }

    Column(Modifier.padding(bottom = Tokens.Space.m), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
        TilePair { tile ->
            if (clearedCount > 0) {
                QuickTile(Icons.AutoMirrored.Rounded.Undo, "Undo", "$clearedCount marked read", {
                    cleared.forEach { (device, panes) -> fleet.setRead(device, panes, read = false) }
                    onCleared(emptyMap())
                }, tile)
            } else {
                QuickTile(
                    Icons.Rounded.DoneAll,
                    "Mark all read",
                    if (unreadCount > 0) "$unreadCount unread" else "Nothing unread",
                    {
                        onCleared(unread)
                        unread.forEach { (device, panes) -> fleet.setRead(device, panes, read = true) }
                    },
                    tile,
                    enabled = unreadCount > 0,
                )
            }
            QuickTile(
                Icons.Rounded.Refresh,
                "Reconnect",
                if (connecting) "Connecting…" else "$online of ${state.machines.size} online",
                {
                    reconnecting = true
                    reconnects++
                    fleet.refreshAll()
                },
                tile,
                enabled = !connecting,
            )
        }
        TilePair { tile ->
            QuickTile(
                Icons.Rounded.Notifications,
                "Push alerts",
                if (settings.pushRelayEnabled) "On" else "Off",
                { fleet.setPushRelayEnabled(!settings.pushRelayEnabled) },
                tile,
                checked = settings.pushRelayEnabled,
            )
            QuickTile(
                Icons.Rounded.Sync,
                "Live sync",
                if (settings.backgroundSync) "On" else "Off",
                {
                    val on = !settings.backgroundSync
                    val applied = LiveSyncService.setRunning(context, on)
                    onUpdate { it.copy(backgroundSync = on && applied) }
                },
                tile,
                checked = settings.backgroundSync,
            )
        }
        TilePair { tile ->
            QuickTile(
                Icons.AutoMirrored.Rounded.VolumeUp,
                "Speak results",
                if (settings.voiceSpeaks) "On" else "Off",
                { onUpdate { it.copy(voiceSpeaks = !it.voiceSpeaks) } },
                tile,
                checked = settings.voiceSpeaks,
            )
            QuickTile(
                when (settings.appearance) {
                    AppAppearance.SYSTEM -> Icons.Rounded.BrightnessAuto
                    AppAppearance.LIGHT -> Icons.Rounded.LightMode
                    AppAppearance.DARK -> Icons.Rounded.DarkMode
                },
                "Theme",
                settings.appearance.title,
                { onUpdate { it.copy(appearance = AppAppearance.entries[(it.appearance.ordinal + 1) % AppAppearance.entries.size]) } },
                tile,
            )
        }
    }
}

@Composable
private fun TilePair(content: @Composable (Modifier) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m)) { content(Modifier.weight(1f)) }
}

@Composable
private fun ComputerCard(machine: MachineState, onClick: () -> Unit) {
    val dot = when (machine.presentedStatus) {
        MachineLinkState.ONLINE -> Tokens.Status.idle
        MachineLinkState.CONNECTING, MachineLinkState.OFFLINE -> Tokens.Status.unknown
        else -> Tokens.Tone.held
    }.current
    Surface(onClick = onClick, shape = RoundedCornerShape(Tokens.Radius.md), color = MaterialTheme.colorScheme.surfaceContainer) {
        Column(Modifier.widthIn(min = 104.dp, max = 180.dp).padding(Tokens.Space.l)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
                Box(Modifier.size(Tokens.Size.unreadDot).clip(CircleShape).background(dot))
                Text(
                    machine.computer.name,
                    style = MaterialTheme.typography.bodyMedium,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Text(
                computerLine(machine),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun UsageRow(reading: ProviderReading, nowMs: Long, position: SettingsItemPosition, onClick: () -> Unit) {
    val window = reading.tightestWindow ?: return
    val tone = when (window.severity) {
        UsageSeverity.NORMAL -> Tokens.Status.idle
        UsageSeverity.WARNING -> Tokens.Tone.waiting
        UsageSeverity.CRITICAL -> Tokens.Tone.attention
    }.current
    SettingsCardItem(position = position, onClick = onClick) {
        Row(
            modifier = Modifier.padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.l),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
        ) {
            AgentIcon(reading.id, size = AgentIconSize.MEDIUM)
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tokens.Space.s)) {
                Row {
                    Text(
                        "${reading.name} · ${window.label}",
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        usageLine(window, nowMs),
                        style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                LinearProgressIndicator(
                    progress = { (window.clampedUsedPercent / 100.0).toFloat() },
                    color = tone,
                    trackColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                    drawStopIndicator = {},
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        }
    }
}
