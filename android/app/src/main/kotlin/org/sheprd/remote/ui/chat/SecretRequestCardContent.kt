package org.sheprd.remote.ui.chat

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.CloudOff
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.SystemUpdate
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import org.sheprd.remote.ui.theme.SheprdColors
import org.sheprd.remote.vault.SecretCardOutcome
import org.sheprd.remote.vault.SecretCardPhase
import org.sheprd.remote.vault.SecretCardState
import org.sheprd.remote.vault.SecretCardStep
import org.sheprd.vault.VaultEntry
import org.sheprd.vault.VaultRefusal
import org.sheprd.vault.VaultRequest
import org.sheprd.vault.VaultWording

/**
 * The `:::secret` card's body, free of the fleet and the vault so it renders in
 * previews and screenshot tests. Details come from the daemon's parse of the request,
 * never from the agent's block, except the key and destination while loading.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun SecretRequestCardContent(
    title: String,
    blockKey: String,
    blockDest: String,
    state: SecretCardState,
    match: VaultEntry?,
    canChoose: Boolean,
    onFill: (VaultEntry) -> Unit,
    onChoose: () -> Unit,
    onEnterOnce: () -> Unit,
    onWriteAnyway: () -> Unit,
    onRetry: () -> Unit,
    onRefresh: () -> Unit,
) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.tertiaryContainer.copy(alpha = 0.45f)),
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.tertiary.copy(alpha = 0.4f)),
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Rounded.Key, contentDescription = null, tint = MaterialTheme.colorScheme.tertiary, modifier = Modifier.size(18.dp))
                Text(title, style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold)
            }
            when (val phase = state.phase) {
                SecretCardPhase.Loading -> {
                    SecretDetails(computer = null, worktree = null, key = blockKey, dest = blockDest)
                    Progress("Checking the computer's requests…")
                }
                SecretCardPhase.Answered -> StatusLine(Icons.Rounded.CheckCircle, SheprdColors.StatusDone, "Answered")
                SecretCardPhase.Unsupported -> StatusLine(
                    Icons.Rounded.SystemUpdate,
                    MaterialTheme.colorScheme.onSurfaceVariant,
                    "This computer can't take secrets from the phone yet; update Sheprd there.",
                )
                SecretCardPhase.Offline -> {
                    StatusLine(Icons.Rounded.CloudOff, MaterialTheme.colorScheme.onSurfaceVariant, "The computer is offline. Answer when it's back.")
                    TextButton(onClick = onRefresh) { Text("Try again") }
                }
                is SecretCardPhase.Failed -> {
                    StatusLine(Icons.Rounded.ErrorOutline, MaterialTheme.colorScheme.error, phase.message)
                    TextButton(onClick = onRefresh) { Text("Try again") }
                }
                is SecretCardPhase.Ready -> ReadyBody(phase.request, state, match, canChoose, onFill, onChoose, onEnterOnce, onWriteAnyway, onRetry)
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun ReadyBody(
    request: VaultRequest,
    state: SecretCardState,
    match: VaultEntry?,
    canChoose: Boolean,
    onFill: (VaultEntry) -> Unit,
    onChoose: () -> Unit,
    onEnterOnce: () -> Unit,
    onWriteAnyway: () -> Unit,
    onRetry: () -> Unit,
) {
    SecretDetails(computer = request.computer, worktree = request.worktree, key = request.key, dest = request.dest)
    if (request.reason.isNotBlank()) AgentReason(request.reason)

    when (val outcome = state.outcome) {
        is SecretCardOutcome.Written -> {
            StatusLine(Icons.Rounded.CheckCircle, SheprdColors.StatusDone, outcome.text)
            outcome.saveNote?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
        is SecretCardOutcome.Refused -> {
            StatusLine(Icons.Rounded.ErrorOutline, MaterialTheme.colorScheme.error, "Refused: ${outcome.text}")
            if (outcome.reason == VaultRefusal.NOT_IGNORED && outcome.canWriteAnyway) {
                OutlinedButton(onClick = onWriteAnyway, enabled = state.step == null) { Text("Write anyway") }
            }
        }
        is SecretCardOutcome.Error -> {
            StatusLine(Icons.Rounded.ErrorOutline, MaterialTheme.colorScheme.error, outcome.text)
            if (outcome.canRetry) OutlinedButton(onClick = onRetry, enabled = state.step == null) { Text("Send again") }
        }
        null -> {}
    }

    when (state.step) {
        SecretCardStep.OPENING -> Progress("Waiting for your fingerprint or face…")
        SecretCardStep.SENDING -> Progress("Sending to ${request.computer.ifBlank { "the computer" }}…")
        SecretCardStep.SAVING -> Progress("Saving to the vault…")
        null -> {}
    }

    val outcome = state.outcome
    if (outcome is SecretCardOutcome.Written || (outcome is SecretCardOutcome.Refused && outcome.canWriteAnyway)) return
    val enabled = state.answerable
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (match != null) {
            Button(onClick = { onFill(match) }, enabled = enabled) { Text("Fill from vault (${match.name})") }
        } else {
            if (canChoose) OutlinedButton(onClick = onChoose, enabled = enabled) { Text("Choose from vault…") }
            Button(onClick = onEnterOnce, enabled = enabled) { Text("Enter once") }
        }
    }
}

/** The request's computer, worktree, key, and destination, as the daemon parsed them. */
@Composable
private fun SecretDetails(computer: String?, worktree: String?, key: String, dest: String) {
    Column(verticalArrangement = Arrangement.spacedBy(3.dp)) {
        computer?.takeIf(String::isNotBlank)?.let { DetailRow("Computer", it, mono = false) }
        worktree?.takeIf(String::isNotBlank)?.let { DetailRow("Worktree", it, mono = true) }
        if (key.isNotBlank()) DetailRow("Key", key, mono = true)
        if (dest.isNotBlank()) DetailRow("Destination", VaultWording.destination(dest), mono = true)
    }
}

@Composable
private fun DetailRow(label: String, value: String, mono: Boolean) {
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(
            label,
            style = MaterialTheme.typography.labelMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.width(84.dp),
        )
        Text(
            value,
            style = MaterialTheme.typography.bodySmall,
            fontFamily = if (mono) FontFamily.Monospace else null,
            fontWeight = FontWeight.Medium,
        )
    }
}

/** The agent's reason: its own words, which the computer did not check, so quoted and set apart. */
@Composable
private fun AgentReason(reason: String) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text("The agent says (unverified):", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Row(Modifier.height(IntrinsicSize.Min)) {
            Box(Modifier.width(3.dp).fillMaxHeight().background(MaterialTheme.colorScheme.outline))
            Text(
                "“${reason.take(MAX_REASON_CHARS)}”",
                style = MaterialTheme.typography.bodySmall,
                fontStyle = FontStyle.Italic,
                maxLines = 6,
                modifier = Modifier.padding(start = 8.dp),
            )
        }
    }
}

@Composable
private fun StatusLine(icon: ImageVector, tint: Color, text: String) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(18.dp))
        Text(text, style = MaterialTheme.typography.bodyMedium, fontWeight = FontWeight.Medium)
    }
}

@Composable
private fun Progress(text: String) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        CircularProgressIndicator(strokeWidth = 2.dp, modifier = Modifier.size(14.dp))
        Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

private const val MAX_REASON_CHARS = 500
