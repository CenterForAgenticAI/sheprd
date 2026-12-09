package org.sheprd.remote.ui.settings

import android.Manifest
import android.os.Build
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Send
import androidx.compose.material.icons.rounded.CheckCircleOutline
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.NotificationsActive
import androidx.compose.material.icons.rounded.NotificationsOff
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.ActivityGrouping
import org.sheprd.model.AgentHighlight
import org.sheprd.model.LiveActivityStyle
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.push.PushUiState
import org.sheprd.remote.system.LiveSyncService
import org.sheprd.remote.system.SheprdNotifications
import org.sheprd.remote.ui.design.SettingsBannerCard
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsChoiceRow
import org.sheprd.remote.ui.design.SettingsExpressiveGroup
import org.sheprd.remote.ui.design.SettingsIconTile
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsSectionHeader
import org.sheprd.remote.ui.design.SettingsStatusPill
import org.sheprd.remote.ui.design.SettingsSwitchRow
import org.sheprd.remote.ui.design.settingsPositionFor
import org.sheprd.remote.ui.components.AgentHighlightScroll
import org.sheprd.remote.ui.components.AgentHighlighted
import org.sheprd.remote.ui.theme.SheprdColors

@Composable
internal fun NotificationsSettingsPage(
    fleet: FleetController,
    state: FleetUiState,
    settings: UserSettings,
    pushUi: PushUiState,
    onRequestPermission: (String) -> Unit,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
) {
    val context = LocalContext.current
    val missingPermission = Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
        !SheprdNotifications.hasPermission(context)

    val (relayBadgeText, relayBadgeColor, relayStatusDetail) = when {
        !settings.pushRelayEnabled -> Triple(
            "Off",
            MaterialTheme.colorScheme.onSurfaceVariant,
            "Handles cleared and revoked from relay",
        )
        !pushUi.fcmTokenAvailable -> Triple(
            "Waiting",
            SheprdColors.StatusWorking,
            "Waiting for FCM registration token",
        )
        pushUi.attested -> Triple(
            "Attested",
            SheprdColors.StatusIdle,
            "${pushUi.environment.wireName} · ${pushUi.environment.host}",
        )
        else -> Triple(
            "Ready",
            SettingsAccents.Computers,
            "Will attest on next computer sync",
        )
    }

    val listState = rememberLazyListState()
    AgentHighlightScroll(listState) { target ->
        when (target) {
            AgentHighlight.PUSH_RELAY -> "push_hdr"
            AgentHighlight.TEST_PUSH -> state.machines.firstOrNull()?.takeIf { !state.demoMode }?.let { "push_dev:${it.computer.device}" } ?: "test_hdr"
            AgentHighlight.LIVE_ACTIVITIES -> "bg_sync"
            else -> null
        }
    }
    LazyColumn(
        state = listState,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        if (missingPermission) {
            item(key = "perm") {
                SettingsBannerCard(
                    icon = Icons.Rounded.NotificationsOff,
                    tint = SettingsAccents.Warning,
                    title = "Android notifications are off",
                    body = "Allow notifications so Sheprd can alert you when an agent asks a question or finishes a task.",
                    actionLabel = "Allow Notifications",
                    onAction = { onRequestPermission(Manifest.permission.POST_NOTIFICATIONS) },
                )
                Spacer(Modifier.height(6.dp))
            }
        }

        item(key = "push_hdr") {
            SettingsSectionHeader(title = "Sealed Push Relay")
            SettingsExpressiveGroup {
                AgentHighlighted(AgentHighlight.PUSH_RELAY) {
                    SettingsSwitchRow(
                        icon = Icons.Rounded.Shield,
                        tint = SettingsAccents.Notifications,
                        title = "Push Relay (Sealed FCM)",
                        subtitle = "Delivers encrypted alerts when Sheprd is closed. Neither ${pushUi.environment.host} nor Google FCM can read message contents.",
                        checked = settings.pushRelayEnabled,
                        position = SettingsItemPosition.FIRST,
                        onCheckedChange = { on -> fleet.setPushRelayEnabled(on) },
                    )
                }
                SettingsCardItem(position = SettingsItemPosition.LAST) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 13.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                text = "Relay Status",
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = relayStatusDetail,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        SettingsStatusPill(text = relayBadgeText, color = relayBadgeColor)
                    }
                }
            }
        }

        pushUi.lastError?.let { err ->
            item(key = "push_err") {
                Spacer(Modifier.height(10.dp))
                SettingsBannerCard(
                    icon = Icons.Rounded.ErrorOutline,
                    tint = MaterialTheme.colorScheme.error,
                    title = "Last push notice",
                    body = err,
                )
            }
        }

        item(key = "test_hdr") {
            SettingsSectionHeader(title = "Test & Delivery")
        }

        if (state.machines.isNotEmpty() && !state.demoMode) {
            itemsIndexed(state.machines, key = { _, m -> "push_dev:${m.computer.device}" }) { index, machine ->
                val delivery = pushUi.perComputerDelivery[machine.computer.device] ?: "not synced"
                val online = machine.status == MachineLinkState.ONLINE
                AgentHighlighted(AgentHighlight.TEST_PUSH) {
                    SettingsCardItem(position = settingsPositionFor(index, state.machines.size)) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 16.dp, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            SettingsIconTile(
                                icon = Icons.Rounded.Computer,
                                tint = if (online) SheprdColors.StatusIdle else MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Text(
                                    text = machine.computer.name,
                                    style = MaterialTheme.typography.bodyLarge,
                                    fontWeight = FontWeight.Medium,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    text = "Delivery: $delivery",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                            FilledTonalButton(
                                enabled = settings.pushRelayEnabled && online,
                                onClick = { fleet.sendComputerTestPush(machine.computer.device) },
                                contentPadding = PaddingValues(horizontal = 14.dp, vertical = 6.dp),
                            ) {
                                Text("Test")
                            }
                        }
                    }
                }
            }
        }

        pushUi.testStatus?.let { ts ->
            item(key = "test_status") {
                Spacer(Modifier.height(8.dp))
                val latency = ts.latencyMs
                val tint = when {
                    ts.error != null -> MaterialTheme.colorScheme.error
                    latency != null -> SheprdColors.StatusIdle
                    else -> SettingsAccents.Computers
                }
                SettingsCardItem(
                    position = SettingsItemPosition.SINGLE,
                    containerColor = tint.copy(alpha = 0.12f),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        when {
                            ts.error != null -> Icon(Icons.Rounded.ErrorOutline, contentDescription = null, tint = tint)
                            latency != null -> Icon(Icons.Rounded.CheckCircleOutline, contentDescription = null, tint = tint)
                            else -> CircularProgressIndicator(modifier = Modifier.size(18.dp), strokeWidth = 2.dp, color = tint)
                        }
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = "Test Push (${ts.source})",
                                style = MaterialTheme.typography.titleSmall,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Text(
                                text = when {
                                    ts.error != null -> ts.error
                                    latency != null -> "Arrived in ${"%.2f".format(latency / 1000.0)}s"
                                    else -> "Sent — waiting for sealed FCM delivery…"
                                },
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                }
            }
        }

        item(key = "test_actions") {
            Spacer(Modifier.height(8.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                FilledTonalButton(
                    enabled = settings.pushRelayEnabled,
                    onClick = { fleet.sendSelfTestPush() },
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(14.dp),
                ) {
                    Icon(Icons.AutoMirrored.Rounded.Send, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("Self-Test Relay", maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                OutlinedButton(
                    onClick = { SheprdNotifications.postTestNotification(context, settings.liveStyle) },
                    modifier = Modifier.weight(1f),
                    shape = RoundedCornerShape(14.dp),
                ) {
                    Icon(Icons.Rounded.NotificationsActive, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(Modifier.width(6.dp))
                    Text("Local Preview", maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
        }

        item(key = "bg_sync") {
            SettingsSectionHeader(title = "Live Progress")
            AgentHighlighted(AgentHighlight.LIVE_ACTIVITIES) {
                SettingsSwitchRow(
                    icon = Icons.Rounded.Sync,
                    tint = SettingsAccents.Relays,
                    title = "Background Live Sync",
                    subtitle = "Keeps an ongoing notification for real-time agent progress & instant question replies.",
                    checked = settings.backgroundSync,
                    position = SettingsItemPosition.SINGLE,
                    onCheckedChange = { on ->
                        val applied = LiveSyncService.setRunning(context, on)
                        onUpdate { it.copy(backgroundSync = if (on) applied else false) }
                    },
                )
            }
        }

        item(key = "style_hdr") {
            SettingsSectionHeader(title = "Notification Style", trailing = settings.liveStyle.title)
            SettingsExpressiveGroup {
                val styles = LiveActivityStyle.entries
                styles.forEachIndexed { index, style ->
                    SettingsChoiceRow(
                        title = style.title,
                        subtitle = style.summary,
                        selected = settings.liveStyle == style,
                        position = settingsPositionFor(index, styles.size),
                        onClick = { onUpdate { it.copy(liveStyle = style) } },
                    )
                }
            }
        }

        item(key = "grouping_hdr") {
            SettingsSectionHeader(title = "Grouping", trailing = settings.activityGrouping.title)
            SettingsExpressiveGroup {
                val groups = ActivityGrouping.entries
                groups.forEachIndexed { index, group ->
                    SettingsChoiceRow(
                        title = group.title,
                        subtitle = group.summary,
                        selected = settings.activityGrouping == group,
                        position = settingsPositionFor(index, groups.size),
                        onClick = { onUpdate { it.copy(activityGrouping = group) } },
                    )
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }
}
