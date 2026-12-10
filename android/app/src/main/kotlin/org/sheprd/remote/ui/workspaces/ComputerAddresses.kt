package org.sheprd.remote.ui.workspaces

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.ErrorOutline
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.model.AddressAttempt
import org.sheprd.model.AddressAttempts
import org.sheprd.model.OriginKind
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.theme.SheprdColors

/**
 * A computer's addresses in the order the phone tries them, then its relay
 * route, each with how the latest try went.
 */
@Composable
internal fun ComputerAddressesCard(fleet: FleetController, machine: MachineState) {
    val all by fleet.attempts.state.collectAsState()
    val attempts = all[machine.computer.device] ?: AddressAttempts()
    val pc = machine.computer
    val online = machine.status == MachineLinkState.ONLINE
    val addresses = pc.sessionOrigins(machine.activeOrigin).filterNot { OriginKind.of(it) == OriginKind.LOOPBACK }
    val connected = machine.activeOrigin?.takeIf { online && it in addresses }
    val relayed = online && machine.activeOrigin != null && connected == null

    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow)) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Addresses", style = MaterialTheme.typography.titleSmall)
            addresses.forEach { origin ->
                AddressRow(origin.removePrefix("https://"), connected = origin == connected, attempt = attempts[origin])
            }
            if (connected == null && attempts.byKey.isNotEmpty()) {
                Text(
                    "This phone tries these in order, then the relay, and keeps retrying on its own.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (pc.relay != null) {
                Text("Relay", style = MaterialTheme.typography.titleSmall)
                AddressRow("Through a relay", connected = relayed, attempt = attempts[AddressAttempts.RELAY].takeIf { connected == null })
            }
        }
    }
}

@Composable
private fun AddressRow(label: String, connected: Boolean, attempt: AddressAttempt?) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Text(
                label,
                style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f, fill = false),
            )
            if (connected) {
                Icon(Icons.Default.CheckCircle, contentDescription = null, tint = SheprdColors.StatusIdle, modifier = Modifier.size(14.dp))
                Text("Connected", style = MaterialTheme.typography.labelSmall, color = SheprdColors.StatusIdle)
            }
        }
        if (!connected) attempt?.let { AttemptLine(it) }
    }
}

/** How the phone's latest try at one address went. */
@Composable
private fun AttemptLine(attempt: AddressAttempt) {
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        when (attempt) {
            AddressAttempt.Trying -> {
                CircularProgressIndicator(Modifier.size(10.dp), strokeWidth = 1.5.dp)
                Text("Trying…", style = MaterialTheme.typography.labelSmall, color = muted)
            }
            AddressAttempt.Answered -> {
                Icon(Icons.Default.Check, contentDescription = null, tint = muted, modifier = Modifier.size(Tokens.Icon.xs))
                Text("Answered", style = MaterialTheme.typography.labelSmall, color = muted)
            }
            is AddressAttempt.Failed -> {
                Icon(Icons.Default.ErrorOutline, contentDescription = null, tint = SheprdColors.PrHeld, modifier = Modifier.size(Tokens.Icon.xs))
                Text(attempt.reason, style = MaterialTheme.typography.labelSmall, color = SheprdColors.PrHeld)
            }
        }
    }
}
