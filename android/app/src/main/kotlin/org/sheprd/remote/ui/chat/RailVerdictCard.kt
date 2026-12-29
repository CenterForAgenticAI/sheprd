package org.sheprd.remote.ui.chat

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.RailBadge
import org.sheprd.model.RailComponent
import org.sheprd.model.RailVerdict
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.current

/** Failed rows listed at most; the panel they are from has them all. */
private const val VERDICT_ROWS = 5

/** The widest a row's detail gets, so its title keeps most of the line. */
private val DETAIL = 140.dp

/** What needs the person, first in the sheet: a headline, then each thing, which opens where it is told in full. */
@Composable
internal fun RailVerdictCard(
    verdict: RailVerdict,
    onPanel: (String) -> Unit,
    onPullRequest: (() -> Unit)?,
    modifier: Modifier = Modifier,
) {
    SheetCard(modifier) {
        Column(Modifier.padding(vertical = Tokens.Space.m)) {
            Text(
                verdict.headline,
                style = MaterialTheme.typography.titleLarge,
                color = Tokens.ToneInk.attention.current,
                modifier = Modifier.padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.xs),
            )
            verdict.rows.take(VERDICT_ROWS).forEach { row ->
                val panel = row.panel
                val open = if (panel != null) ({ onPanel(panel) }) else onPullRequest
                Row(
                    Modifier
                        .fillMaxWidth()
                        .then(if (open != null) Modifier.clickable(role = Role.Button, onClick = open) else Modifier)
                        .sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
                        .padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.xs),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
                ) {
                    RailDot(Tokens.Tone.attention.current)
                    Text(
                        row.title,
                        style = MaterialTheme.typography.bodyMedium,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    row.detail?.let {
                        Text(
                            it,
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.widthIn(max = DETAIL),
                        )
                    }
                    if (open != null) Chevron()
                }
            }
            if (verdict.rows.size > VERDICT_ROWS) {
                Text(
                    "${verdict.rows.size - VERDICT_ROWS} more",
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.xs),
                )
            }
        }
    }
}

@Composable
internal fun RailDot(color: Color) {
    Box(Modifier.size(Tokens.Size.unreadDot).clip(CircleShape).background(color))
}

/** One section or panel in the sheet's overview: what it is, where it stands, and a way in. */
@Composable
internal fun ActivityLine(
    icon: ImageVector,
    tint: Color,
    title: String,
    position: SettingsItemPosition,
    onClick: () -> Unit,
    summary: String? = null,
    badge: RailBadge? = null,
    progress: RailComponent.Progress? = null,
) {
    SettingsCardItem(position, containerColor = MaterialTheme.colorScheme.surfaceContainerHigh, onClick = onClick) {
        Column(
            Modifier.sizeIn(minHeight = Tokens.Size.tapTargetAndroid).padding(horizontal = Tokens.Space.l, vertical = Tokens.Space.m),
            verticalArrangement = Arrangement.spacedBy(Tokens.Space.s, Alignment.CenterVertically),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
                Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(Tokens.Icon.md))
                Text(
                    title,
                    style = MaterialTheme.typography.bodyLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                if (summary != null) {
                    Text(
                        summary,
                        style = MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum"),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                if (badge != null) RailBadgePill(badge)
                Chevron()
            }
            if (progress != null) RailProgressView(progress, legend = false)
        }
    }
}
