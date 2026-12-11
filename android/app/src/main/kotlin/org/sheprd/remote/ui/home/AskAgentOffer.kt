package org.sheprd.remote.ui.home

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.FilterListOff
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.unit.dp
import org.sheprd.remote.data.AgentFinder
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.design.ButtonRole
import org.sheprd.remote.ui.design.SheprdButton
import org.sheprd.remote.ui.design.Tokens

/** Asking an agent for what a search missed, as the search's button shows it. */
internal data class AskAgentOffer(val starting: Boolean, val error: String?, val onAsk: () -> Unit) {
    val label: String get() = if (starting) "Starting…" else "Ask an Agent"
}

/** The offer for [query], null for a blank one or while no computer is connected. [place] is where the person stands. */
@Composable
internal fun rememberAskAgentOffer(
    fleet: FleetController,
    state: FleetUiState,
    query: String,
    filteredDevice: String?,
    place: () -> String,
): AskAgentOffer? {
    if (query.isBlank()) return null
    val device = remember(state.machines, filteredDevice) {
        AgentFinder.computer(filteredDevice, fleet.recentWorkspace(), state.machines)
    } ?: return null
    val attempt by fleet.finder.attempt.collectAsState()
    val creations by fleet.creations.items.collectAsState()
    val focusManager = LocalFocusManager.current
    val status = AgentFinder.status(query, attempt, creations)
    return AskAgentOffer(status.starting, status.error) {
        // The toast that follows it lies beneath the keyboard.
        focusManager.clearFocus()
        fleet.askAgent(query, device, place())
    }
}

/** A search or filter that found nothing at all: an agent can look for it, or everything shows again. */
@Composable
internal fun NothingMatched(offer: AskAgentOffer?, onShowAll: () -> Unit) {
    EmptyStateView(
        title = "No matching agents",
        subtitle = if (offer != null) {
            "Nothing matched. An agent can look through your chats, spaces, and pull requests for it."
        } else {
            "Try clearing your search or active filter to see all running chats and agents."
        },
        icon = Icons.Rounded.SearchOff,
        accent = MaterialTheme.colorScheme.secondary,
        footnote = offer?.error,
        primaryActionLabel = offer?.label ?: SHOW_ALL,
        primaryActionIcon = if (offer != null) Icons.Rounded.AutoAwesome else Icons.Rounded.FilterListOff,
        onPrimaryAction = offer?.onAsk ?: onShowAll,
        primaryEnabled = offer?.starting != true,
        secondaryActionLabel = if (offer != null) SHOW_ALL else null,
        onSecondaryAction = onShowAll,
        prominentPrimary = offer != null,
        compact = true,
        modifier = Modifier.padding(vertical = Tokens.Space.xxxl),
    )
}

private const val SHOW_ALL = "Show All Agents"

/** No agents matched, above what the Library found. */
@Composable
internal fun NoAgentsMatched(offer: AskAgentOffer?) {
    Column(Modifier.fillMaxWidth().padding(horizontal = Tokens.Space.xs)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                "No matching agents",
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.weight(1f).padding(vertical = 12.dp),
            )
            if (offer != null) {
                SheprdButton(offer.label, offer.onAsk, role = ButtonRole.QUIET, icon = Icons.Rounded.AutoAwesome, enabled = !offer.starting)
            }
        }
        offer?.error?.let {
            Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
        }
    }
}
