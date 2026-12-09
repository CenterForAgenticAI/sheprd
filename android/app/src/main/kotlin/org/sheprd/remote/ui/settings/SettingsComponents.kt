package org.sheprd.remote.ui.settings

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.data.UserSettings

/** Harmonious semantic accent tints for Settings icon badges across light, dark, and monochrome dynamic themes. */
internal object SettingsAccents {
    val Computers = Color(0xFF4C8DF6)
    val Fleet = Color(0xFF7B74F7)
    val Relays = Color(0xFF1CB5A3)
    val GitHub = Color(0xFF9E6CE6)
    val Notifications = Color(0xFFEF626C)
    val Chats = Color(0xFF34B37E)
    val Voice = Color(0xFFE85D9E)
    val TerminalKeys = Color(0xFF5FA8D3)
    val Sounds = Color(0xFFF09A3E)
    val Font = Color(0xFF9E6CE6)
    val Links = Color(0xFF38A3E8)
    val Privacy = Color(0xFF5E81F4)
    val Warning = Color(0xFFF5A623)
}

internal enum class SettingsItemPosition {
    SINGLE,
    FIRST,
    MIDDLE,
    LAST,
}

internal fun settingsPositionFor(index: Int, count: Int): SettingsItemPosition = when {
    count <= 1 -> SettingsItemPosition.SINGLE
    index <= 0 -> SettingsItemPosition.FIRST
    index >= count - 1 -> SettingsItemPosition.LAST
    else -> SettingsItemPosition.MIDDLE
}

internal fun settingsItemShape(position: SettingsItemPosition): Shape {
    val outer = 22.dp
    val inner = 6.dp
    return when (position) {
        SettingsItemPosition.SINGLE -> RoundedCornerShape(outer)
        SettingsItemPosition.FIRST -> RoundedCornerShape(topStart = outer, topEnd = outer, bottomStart = inner, bottomEnd = inner)
        SettingsItemPosition.MIDDLE -> RoundedCornerShape(inner)
        SettingsItemPosition.LAST -> RoundedCornerShape(topStart = inner, topEnd = inner, bottomStart = outer, bottomEnd = outer)
    }
}

@Composable
internal fun SettingsSectionHeader(
    title: String,
    modifier: Modifier = Modifier,
    trailing: String? = null,
) {
    Row(
        modifier = modifier
            .fillMaxWidth()
            .padding(start = 12.dp, end = 12.dp, top = 14.dp, bottom = 6.dp),
        horizontalArrangement = Arrangement.SpaceBetween,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            text = title,
            style = MaterialTheme.typography.labelLarge,
            fontWeight = FontWeight.SemiBold,
            color = MaterialTheme.colorScheme.primary,
        )
        if (!trailing.isNullOrBlank()) {
            Text(
                text = trailing,
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
internal fun SettingsExpressiveGroup(
    modifier: Modifier = Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(
        modifier = modifier.fillMaxWidth(),
        verticalArrangement = Arrangement.spacedBy(2.dp),
        content = content,
    )
}

@Composable
internal fun SettingsCardItem(
    position: SettingsItemPosition,
    modifier: Modifier = Modifier,
    containerColor: Color = MaterialTheme.colorScheme.surfaceContainer,
    border: BorderStroke? = null,
    onClick: (() -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    val shape = settingsItemShape(position)
    Surface(
        modifier = modifier
            .fillMaxWidth()
            .clip(shape)
            .then(if (onClick != null) Modifier.clickable(onClick = onClick) else Modifier),
        shape = shape,
        color = containerColor,
        border = border,
        content = content,
    )
}

@Composable
internal fun SettingsIconBadge(
    icon: ImageVector,
    tint: Color,
    modifier: Modifier = Modifier,
    size: Dp = 40.dp,
    iconSize: Dp = 20.dp,
) {
    Box(
        modifier = modifier
            .size(size)
            .clip(RoundedCornerShape(12.dp))
            .background(tint.copy(alpha = 0.16f)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = null,
            tint = tint,
            modifier = Modifier.size(iconSize),
        )
    }
}

@Composable
internal fun SettingsStatusPill(
    text: String,
    color: Color,
    modifier: Modifier = Modifier,
    monospace: Boolean = false,
) {
    Surface(
        modifier = modifier,
        color = color.copy(alpha = 0.15f),
        shape = RoundedCornerShape(50),
    ) {
        Text(
            text = text,
            color = color,
            style = MaterialTheme.typography.labelSmall.copy(
                fontWeight = FontWeight.SemiBold,
                fontFamily = if (monospace) FontFamily.Monospace else FontFamily.Default,
            ),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.padding(horizontal = 8.dp, vertical = 3.dp),
        )
    }
}

@Composable
internal fun SettingsNavRow(
    icon: ImageVector,
    tint: Color,
    title: String,
    subtitle: String,
    position: SettingsItemPosition,
    onClick: () -> Unit,
    dotColor: Color? = null,
    badgeText: String? = null,
    badgeColor: Color = MaterialTheme.colorScheme.primary,
) {
    SettingsCardItem(position = position, onClick = onClick) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 13.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            SettingsIconBadge(icon = icon, tint = tint)
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.bodyLarge,
                    fontWeight = FontWeight.Medium,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                ) {
                    if (dotColor != null) {
                        Box(
                            modifier = Modifier
                                .size(7.dp)
                                .clip(CircleShape)
                                .background(dotColor),
                        )
                    }
                    Text(
                        text = subtitle,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            if (!badgeText.isNullOrBlank()) {
                SettingsStatusPill(text = badgeText, color = badgeColor)
            }
            Icon(
                imageVector = Icons.Rounded.ChevronRight,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.65f),
                modifier = Modifier.size(20.dp),
            )
        }
    }
}

@Composable
internal fun SettingsSwitchRow(
    icon: ImageVector,
    tint: Color,
    title: String,
    subtitle: String? = null,
    checked: Boolean,
    position: SettingsItemPosition,
    onCheckedChange: (Boolean) -> Unit,
    enabled: Boolean = true,
    badgeText: String? = null,
    badgeColor: Color = MaterialTheme.colorScheme.tertiary,
    subtitleColor: Color = MaterialTheme.colorScheme.onSurfaceVariant,
) {
    SettingsCardItem(
        position = position,
        onClick = if (enabled) {
            { onCheckedChange(!checked) }
        } else {
            null
        },
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 16.dp, vertical = 13.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            SettingsIconBadge(icon = icon, tint = tint)
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(3.dp),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        text = title,
                        style = MaterialTheme.typography.bodyLarge,
                        fontWeight = FontWeight.Medium,
                        color = MaterialTheme.colorScheme.onSurface,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (!badgeText.isNullOrBlank()) {
                        SettingsStatusPill(text = badgeText, color = badgeColor)
                    }
                }
                if (!subtitle.isNullOrBlank()) {
                    Text(
                        text = subtitle,
                        style = MaterialTheme.typography.bodySmall,
                        color = subtitleColor,
                    )
                }
            }
            Switch(
                checked = checked,
                onCheckedChange = onCheckedChange,
                enabled = enabled,
            )
        }
    }
}

@Composable
internal fun SettingsChoiceRow(
    title: String,
    subtitle: String? = null,
    selected: Boolean,
    position: SettingsItemPosition,
    onClick: () -> Unit,
) {
    val containerColor = if (selected) {
        MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.42f)
    } else {
        MaterialTheme.colorScheme.surfaceContainer
    }
    SettingsCardItem(
        position = position,
        containerColor = containerColor,
        onClick = onClick,
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            RadioButton(selected = selected, onClick = onClick)
            Column(
                modifier = Modifier.weight(1f),
                verticalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                Text(
                    text = title,
                    style = MaterialTheme.typography.bodyLarge,
                    fontWeight = if (selected) FontWeight.SemiBold else FontWeight.Medium,
                    color = MaterialTheme.colorScheme.onSurface,
                )
                if (!subtitle.isNullOrBlank()) {
                    Text(
                        text = subtitle,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

@Composable
internal fun SettingsBannerCard(
    icon: ImageVector,
    tint: Color,
    title: String,
    body: String,
    modifier: Modifier = Modifier,
    actionLabel: String? = null,
    onAction: (() -> Unit)? = null,
    secondaryActionLabel: String? = null,
    onSecondaryAction: (() -> Unit)? = null,
) {
    Surface(
        modifier = modifier.fillMaxWidth(),
        shape = RoundedCornerShape(22.dp),
        color = tint.copy(alpha = 0.12f),
        border = BorderStroke(1.dp, tint.copy(alpha = 0.30f)),
    ) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                verticalAlignment = Alignment.Top,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                SettingsIconBadge(icon = icon, tint = tint, size = 36.dp, iconSize = 18.dp)
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Text(
                        text = title,
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                    Text(
                        text = body,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            if (actionLabel != null && onAction != null) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    FilledTonalButton(
                        onClick = onAction,
                        colors = ButtonDefaults.filledTonalButtonColors(
                            containerColor = tint.copy(alpha = 0.22f),
                            contentColor = MaterialTheme.colorScheme.onSurface,
                        ),
                    ) {
                        Text(actionLabel)
                    }
                    if (secondaryActionLabel != null && onSecondaryAction != null) {
                        TextButton(onClick = onSecondaryAction) {
                            Text(secondaryActionLabel)
                        }
                    }
                }
            }
        }
    }
}

@Composable
internal fun SettingsFootnote(
    text: String,
    modifier: Modifier = Modifier,
) {
    Text(
        text = text,
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = modifier.padding(horizontal = 12.dp, vertical = 4.dp),
    )
}

/** Pure formatting & validation helpers used across Settings hub and subpages. */
internal object SettingsFormatting {
    fun computersSummary(machines: List<MachineState>): String {
        if (machines.isEmpty()) return "None paired"
        val online = machines.count { it.presentedStatus == MachineLinkState.ONLINE }
        val paired = if (machines.size == 1) "1 paired" else "${machines.size} paired"
        return if (online > 0) "$paired · $online online" else "$paired · Offline"
    }

    fun relaysSummary(settings: UserSettings): String {
        val total = settings.relays.size
        val enabled = settings.relays.count { it.enabled }
        return when {
            total == 0 -> "None configured"
            enabled == total -> "$enabled enabled"
            else -> "$enabled of $total enabled"
        }
    }

    fun githubSummary(settings: UserSettings): String = when {
        settings.githubToken.isNotBlank() && settings.githubLogin.isNotBlank() ->
            "@${settings.githubLogin} · ${settings.githubHost}"
        settings.githubToken.isNotBlank() ->
            "Signed in · ${settings.githubHost}"
        else -> "Leased from computers"
    }

    fun notificationsSummary(settings: UserSettings): String {
        val push = if (settings.pushRelayEnabled) "Push on" else "Push off"
        return "${settings.liveStyle.title} · $push"
    }

    fun chatsSummary(settings: UserSettings): String {
        val count = settings.shortcuts.visible().size
        val shortcutsLabel = when (count) {
            0 -> "No shortcuts"
            1 -> "1 shortcut"
            else -> "$count shortcuts"
        }
        return "${settings.titleLines}L title · ${settings.detailLines}L detail · $shortcutsLabel"
    }

    fun soundsSummary(settings: UserSettings): String = when {
        settings.effectSounds && settings.haptics -> "Sounds & haptics on"
        settings.effectSounds -> "Sounds only"
        settings.haptics -> "Haptics only"
        else -> "Quiet"
    }

    fun privacySummary(settings: UserSettings): String =
        if (settings.requireBiometricLock) "Biometric lock on" else "App lock off"

    fun fontSummary(settings: UserSettings): String =
        "${settings.appFont.title} · ${settings.textSize.title}"

    fun machineStatusLabel(status: MachineLinkState): String = when (status) {
        MachineLinkState.ONLINE -> "Online"
        MachineLinkState.CONNECTING -> "Connecting"
        MachineLinkState.OFFLINE -> "Offline"
        MachineLinkState.REVOKED -> "Unpaired"
        MachineLinkState.OUTDATED -> "Update needed"
    }

    fun isValidRelayUrl(raw: String): Boolean {
        val trimmed = raw.trim()
        if (!trimmed.startsWith("https://")) return false
        val host = trimmed.removePrefix("https://").substringBefore('/').substringBefore(':')
        return host.isNotBlank() && '.' in host
    }
}
