package org.sheprd.remote.ui.design

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.tooling.preview.Preview
import org.sheprd.model.Home
import org.sheprd.remote.ui.theme.SheprdTheme

/** What leads a [SectionHeader]'s title: nothing, a status (a dot, or the orbit while working), or a glyph. */
sealed interface SectionLead {
    data object None : SectionLead
    data class Status(val status: Home.AgentStatus) : SectionLead
    data class Glyph(val icon: ImageVector, val tint: Color) : SectionLead
}

/**
 * A list section's header: a fold chevron when it can fold, an optional
 * status or glyph, the title, and a count in tabular digits. Muted, so the
 * rows stay the focus. Tapping it folds the section.
 */
@Composable
fun SectionHeader(
    title: String,
    modifier: Modifier = Modifier,
    count: Int? = null,
    lead: SectionLead = SectionLead.None,
    folded: Boolean? = null,
    onToggle: (() -> Unit)? = null,
) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val tap = if (onToggle != null) {
        Modifier
            .clickable(role = Role.Button, onClick = onToggle)
            .semantics { if (folded != null) stateDescription = if (folded) "Collapsed" else "Expanded" }
    } else {
        Modifier
    }
    Row(
        modifier = modifier
            .fillMaxWidth()
            .sizeIn(minHeight = Tokens.Size.tapTargetAndroid)
            .then(tap)
            .padding(horizontal = Tokens.Space.xs),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        if (folded != null) {
            Icon(
                if (folded) Icons.Rounded.ChevronRight else Icons.Rounded.ExpandMore,
                contentDescription = null,
                tint = muted,
                modifier = Modifier.size(Tokens.Icon.md),
            )
        }
        when (lead) {
            SectionLead.None -> Unit
            is SectionLead.Status -> when (lead.status) {
                Home.AgentStatus.WORKING -> WorkingOrbit(size = Tokens.Icon.sm)
                else -> Icon(
                    lead.status.badgeIcon() ?: Icons.Rounded.Star,
                    contentDescription = lead.status.label,
                    tint = lead.status.token().current,
                    modifier = Modifier.size(Tokens.Icon.sm),
                )
            }
            is SectionLead.Glyph -> Icon(lead.icon, contentDescription = null, tint = lead.tint, modifier = Modifier.size(Tokens.Icon.sm))
        }
        Text(
            text = title,
            style = MaterialTheme.typography.titleSmall,
            fontWeight = FontWeight.SemiBold,
            color = MaterialTheme.colorScheme.onSurface,
        )
        if (count != null) {
            Text(
                text = "$count",
                style = MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum"),
                color = muted,
            )
        }
        Spacer(Modifier.weight(1f))
    }
}

@Preview(name = "Section headers")
@Composable
private fun SectionHeaderPreview() {
    SheprdTheme {
        Column(Modifier.padding(Tokens.Space.xl)) {
            SectionHeader("Needs you", count = 2, lead = SectionLead.Status(Home.AgentStatus.BLOCKED), folded = false, onToggle = {})
            SectionHeader("Working", count = 5, lead = SectionLead.Status(Home.AgentStatus.WORKING), folded = false, onToggle = {})
            SectionHeader("Favorites", count = 3, lead = SectionLead.Glyph(Icons.Rounded.Star, Tokens.Tone.waiting.current), folded = true, onToggle = {})
            SectionHeader("Pull requests")
        }
    }
}
