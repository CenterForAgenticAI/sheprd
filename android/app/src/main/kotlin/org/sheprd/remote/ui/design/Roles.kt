package org.sheprd.remote.ui.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.BugReport
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Hardware
import androidx.compose.material.icons.rounded.Lightbulb
import androidx.compose.material.icons.rounded.Map
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Shield
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import org.sheprd.model.AgentRole
import org.sheprd.model.PromptRole

private val AgentRole.glyph: ImageVector
    get() = when (icon) {
        "hammer" -> Icons.Rounded.Hardware
        "eye" -> Icons.Rounded.Visibility
        "shield" -> Icons.Rounded.Shield
        "map" -> Icons.Rounded.Map
        "bug" -> Icons.Rounded.BugReport
        "pencil" -> Icons.Rounded.Edit
        "search" -> Icons.Rounded.Search
        "lightbulb" -> Icons.Rounded.Lightbulb
        "chart" -> Icons.Rounded.BarChart
        else -> Icons.Rounded.Star
    }

/** The fill of the role's badge, and of the message field's edge. */
val AgentRole.fill: Color get() = Tokens.role[color] ?: Tokens.role.getValue("slate")

/** The role's color for its name as text. */
val AgentRole.ink: Color
    @Composable get() = (Tokens.roleInk[color] ?: Tokens.roleInk.getValue("slate")).current

/**
 * What an agent acts as: a white mark on the role's color, in an agent tile's
 * proportions. An agent in no role shows none. Decorative: its name stands
 * beside it. Matches the iOS `RoleBadge`.
 */
@Composable
fun RoleBadge(role: AgentRole, modifier: Modifier = Modifier, size: Dp = Tokens.Size.agentIconMedium) {
    Box(
        modifier.size(size).clip(RoundedCornerShape(size * Tokens.Ratio.tileRadius)).background(role.fill),
        contentAlignment = Alignment.Center,
    ) {
        Icon(role.glyph, contentDescription = null, tint = Color.White, modifier = Modifier.size(size * Tokens.Ratio.tileGlyph))
    }
}

/** The line over the prompt that switched roles: a rule with the new role's badge and name in it. */
@Composable
fun RoleSwitchLine(prompt: PromptRole, modifier: Modifier = Modifier) {
    Row(
        modifier.fillMaxWidth().padding(vertical = Tokens.Space.s).semantics(mergeDescendants = true) {},
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        HorizontalDivider(Modifier.weight(1f))
        prompt.role?.let { RoleBadge(it, size = Tokens.Size.agentIconSmall) }
        Text(
            prompt.switchText,
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        HorizontalDivider(Modifier.weight(1f))
    }
}

/** Who answers a prompt sent in a role: its badge and name, then the [agent]. */
@Composable
fun RoleByline(role: AgentRole, agent: String, modifier: Modifier = Modifier) {
    Row(
        modifier.fillMaxWidth().clearAndSetSemantics { contentDescription = "${role.name}, $agent" },
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.m),
    ) {
        RoleBadge(role, size = Tokens.Size.agentIconSmall)
        Text(
            role.name,
            style = MaterialTheme.typography.labelLarge.copy(fontWeight = FontWeight.SemiBold),
            color = role.ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f, fill = false),
        )
        Text(agent, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1)
    }
}
