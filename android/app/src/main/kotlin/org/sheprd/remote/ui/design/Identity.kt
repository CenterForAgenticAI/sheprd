package org.sheprd.remote.ui.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.material.icons.rounded.PriorityHigh
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.sp
import org.sheprd.model.AgentMark
import org.sheprd.model.Home
import org.sheprd.remote.R
import org.sheprd.remote.ui.theme.SheprdTheme

/** The three agent icon sizes: inline beside text, in rows, and in headers. */
enum class AgentIconSize(val dp: Dp) {
    SMALL(Tokens.Size.agentIconSmall),
    MEDIUM(Tokens.Size.agentIconMedium),
    LARGE(Tokens.Size.agentIconLarge),
}

private fun agentLogo(mark: String): Int? = when (mark) {
    "agy" -> R.drawable.ic_agent_agy
    "claude" -> R.drawable.ic_agent_claude
    "codex" -> R.drawable.ic_agent_codex
    "gemini" -> R.drawable.ic_agent_gemini
    "copilot" -> R.drawable.ic_agent_copilot
    "cursor" -> R.drawable.ic_agent_cursor
    "opencode" -> R.drawable.ic_agent_opencode
    "pi" -> R.drawable.ic_agent_pi
    else -> null
}

/** The glyph a status badge or Color Correction rail draws, or null for statuses that show none. */
fun Home.AgentStatus.badgeIcon(): ImageVector? = when (this) {
    Home.AgentStatus.BLOCKED -> Icons.Rounded.PriorityHigh
    Home.AgentStatus.WORKING -> Icons.Rounded.MoreHoriz
    Home.AgentStatus.DONE -> Icons.Rounded.Check
    Home.AgentStatus.IDLE, Home.AgentStatus.UNKNOWN -> null
}

/**
 * An agent's mark on its brand tile (radius size × 0.28, logo at size × 0.62),
 * or its initial on a neutral tile, with a [StatusBadge] in the corner while it
 * needs you, works, or is done. Matches the iOS `AgentIcon`.
 */
@Composable
fun AgentIcon(
    agent: String?,
    modifier: Modifier = Modifier,
    size: AgentIconSize = AgentIconSize.MEDIUM,
    status: Home.AgentStatus = Home.AgentStatus.IDLE,
    asking: Boolean = false,
) {
    val mark = AgentMark.named(agent)
    val brand = Tokens.agent[mark]
    val logo = agentLogo(mark)
    val tile = brand ?: MaterialTheme.colorScheme.surfaceContainerHighest
    val ink = if (brand != null) Color.White else MaterialTheme.colorScheme.onSurface
    val shown = if (asking) Home.AgentStatus.BLOCKED else status
    val side = size.dp
    Box(modifier = modifier.size(side)) {
        Box(
            modifier = Modifier
                .size(side)
                .clip(RoundedCornerShape(side * Tokens.Ratio.tileRadius))
                .background(tile),
            contentAlignment = Alignment.Center,
        ) {
            if (logo != null) {
                Icon(
                    painter = painterResource(logo),
                    contentDescription = AgentMark.displayName(agent),
                    tint = ink,
                    modifier = Modifier.size(side * Tokens.Ratio.tileGlyph),
                )
            } else {
                Text(
                    text = mark.firstOrNull()?.uppercase() ?: "?",
                    color = ink,
                    fontWeight = FontWeight.Bold,
                    fontSize = (side.value * 0.46f).sp,
                )
            }
        }
        if (shown.badgeIcon() != null) {
            StatusBadge(
                status = shown,
                modifier = Modifier
                    .align(Alignment.BottomEnd)
                    .offset(x = Tokens.Space.xs, y = Tokens.Space.xs),
            )
        }
    }
}

/**
 * A round status badge: the status color with its glyph, ringed in the
 * surface so it reads on any tile. Draws nothing for idle or unknown. The
 * glyph always shows, so the badge never relies on color alone.
 */
@Composable
fun StatusBadge(status: Home.AgentStatus, modifier: Modifier = Modifier) {
    val icon = status.badgeIcon() ?: return
    Box(
        modifier = modifier
            .size(Tokens.Size.statusBadge)
            .clip(CircleShape)
            .background(MaterialTheme.colorScheme.surface)
            .padding(Tokens.Space.xxs)
            .clip(CircleShape)
            .background(status.token().current),
        contentAlignment = Alignment.Center,
    ) {
        Icon(icon, contentDescription = status.label, tint = Color.White, modifier = Modifier.size(Tokens.Icon.badge))
    }
}

/** A repository's white initial on its hashed palette solid, the same color the iOS app gives the name. */
@Composable
fun RepositoryAvatar(label: String, modifier: Modifier = Modifier, size: Dp = Tokens.Size.agentIconMedium) {
    Box(
        modifier = modifier
            .size(size)
            .clip(RoundedCornerShape(size * Tokens.Ratio.tileRadius))
            .background(Tokens.repoSolid(label)),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = label.firstOrNull()?.uppercase() ?: "?",
            color = Color.White,
            fontWeight = FontWeight.Bold,
            fontSize = (size.value * 0.52f).sp,
        )
    }
}

@Preview(name = "Agent icons")
@Composable
private fun AgentIconPreview() {
    SheprdTheme {
        Row(Modifier.padding(Tokens.Space.xl), horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l), verticalAlignment = Alignment.CenterVertically) {
            AgentIcon("claude", status = Home.AgentStatus.BLOCKED)
            AgentIcon("codex", status = Home.AgentStatus.WORKING)
            AgentIcon("gemini", status = Home.AgentStatus.DONE)
            AgentIcon("copilot")
            AgentIcon("claude", size = AgentIconSize.SMALL)
            AgentIcon("claude", size = AgentIconSize.LARGE)
            AgentIcon("unknown-agent")
            RepositoryAvatar("sheprd")
        }
    }
}
