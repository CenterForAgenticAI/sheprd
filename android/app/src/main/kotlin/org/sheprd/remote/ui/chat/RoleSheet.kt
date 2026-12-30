package org.sheprd.remote.ui.chat

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import kotlinx.coroutines.CancellationException
import org.sheprd.model.AgentRole
import org.sheprd.model.RoleBrief
import org.sheprd.model.RoleList
import org.sheprd.remote.ui.design.RoleBadge
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.settingsPositionFor

/** What the sheet knows of the computer's roles. */
internal sealed class RolesOffered {
    data object Loading : RolesOffered()
    data class Failed(val message: String) : RolesOffered()
    data class Listed(val roles: List<RoleBrief>) : RolesOffered()
}

/**
 * Picks what the chat's agent acts as, from the roles of the computer it runs
 * on. With roles [enabled] off in Settings, a chat already in one can only
 * keep it or end it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun RoleSheet(
    current: AgentRole?,
    enabled: Boolean,
    load: suspend () -> RoleList?,
    onPick: (RoleBrief?) -> Unit,
    onDismiss: () -> Unit,
) {
    var offered by remember { mutableStateOf<RolesOffered>(RolesOffered.Loading) }
    var attempt by remember { mutableIntStateOf(0) }
    LaunchedEffect(attempt) {
        offered = RolesOffered.Loading
        offered = try {
            load()?.let { RolesOffered.Listed(it.roles) }
                ?: RolesOffered.Failed("Update Sheprd on this computer to pick a role.")
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            RolesOffered.Failed(e.message ?: "Couldn't load the roles.")
        }
    }
    ModalBottomSheet(onDismissRequest = onDismiss) {
        RoleSheetContent(offered, current, enabled, onRetry = { attempt++ }) { picked ->
            onPick(picked)
            onDismiss()
        }
    }
}

/** The sheet's content, apart from the sheet itself so the catalog and tests can draw it. */
@Composable
internal fun RoleSheetContent(
    offered: RolesOffered,
    current: AgentRole?,
    enabled: Boolean,
    onRetry: () -> Unit,
    onPick: (RoleBrief?) -> Unit,
) {
    val listed = (offered as? RolesOffered.Listed)?.roles.orEmpty()
    val acting = current?.let { role -> listed.firstOrNull { it.id == role.id } }
    val roles = if (enabled) listed else listOfNotNull(acting)
    // A role since removed from the computer, or not yet loaded, still shows as the current one.
    val missing = current?.takeIf { acting == null }
    val count = 1 + roles.size + if (missing != null) 1 else 0
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Column(
        Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = Tokens.Space.xl).padding(bottom = Tokens.Space.xxxl),
        verticalArrangement = Arrangement.spacedBy(Tokens.Space.l),
    ) {
        Text(
            "Role",
            style = MaterialTheme.typography.titleLarge,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.padding(start = Tokens.Space.xs).semantics { heading() },
        )
        Column(Modifier.selectableGroup(), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
            RoleRow(null, "No role", null, "Your prompts as they are", current == null, 0, count) { onPick(null) }
            missing?.let { RoleRow(it, it.name, null, "", true, 1, count, onPick = null) }
            roles.forEachIndexed { index, brief ->
                RoleRow(brief.role, brief.name, brief.modeLabel, brief.summary, brief.id == current?.id, count - roles.size + index, count) {
                    onPick(brief)
                }
            }
        }
        when (offered) {
            RolesOffered.Loading -> Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                CircularProgressIndicator(Modifier.size(Tokens.Icon.lg))
            }
            is RolesOffered.Failed -> Row(verticalAlignment = Alignment.CenterVertically) {
                Text(offered.message, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
                TextButton(onClick = onRetry) { Text("Try again") }
            }
            is RolesOffered.Listed -> Text(
                if (enabled) {
                    "Its instructions go with your next prompt. They guide the agent and do not restrict it."
                } else {
                    "Turn on Agent Roles in Settings to pick another."
                },
                style = MaterialTheme.typography.bodySmall,
                color = muted,
                modifier = Modifier.padding(horizontal = Tokens.Space.xs),
            )
        }
        acting?.let { Instructions(it) }
    }
}

@Composable
private fun RoleRow(
    role: AgentRole?,
    name: String,
    mode: String?,
    detail: String,
    selected: Boolean,
    index: Int,
    count: Int,
    onPick: (() -> Unit)?,
) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    SettingsCardItem(position = settingsPositionFor(index, count)) {
        Row(
            Modifier
                .fillMaxWidth()
                .selectable(selected, enabled = onPick != null, role = Role.RadioButton) { onPick?.invoke() }
                .testTag("role-${role?.id ?: "none"}")
                .heightIn(min = Tokens.Size.tapTargetAndroid)
                .padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.l),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
        ) {
            // No role has no badge, but its words line up with the others.
            if (role != null) RoleBadge(role) else Spacer(Modifier.size(Tokens.Size.agentIconMedium))
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
                Text(
                    buildAnnotatedString {
                        withStyle(SpanStyle(fontWeight = FontWeight.SemiBold)) { append(name) }
                        if (mode != null) withStyle(SpanStyle(color = muted)) { append(" · $mode") }
                    },
                    style = MaterialTheme.typography.bodyLarge,
                )
                if (detail.isNotEmpty()) Text(detail, style = MaterialTheme.typography.bodyMedium, color = muted, maxLines = 2)
            }
            if (selected) Icon(Icons.Rounded.Check, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(Tokens.Icon.md))
        }
    }
}

/** What the current role tells the agent, behind a tap. */
@Composable
private fun Instructions(brief: RoleBrief) {
    var open by remember(brief.id) { mutableStateOf(false) }
    SettingsCardItem(position = settingsPositionFor(0, 1), onClick = { open = !open }) {
        Column(Modifier.fillMaxWidth().padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.l), verticalArrangement = Arrangement.spacedBy(Tokens.Space.m)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(if (open) "Hide instructions" else "Show instructions", Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
                Icon(if (open) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore, contentDescription = null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (open) SelectionContainer { Text(brief.instructions.trim(), style = MaterialTheme.typography.bodyMedium) }
        }
    }
}
