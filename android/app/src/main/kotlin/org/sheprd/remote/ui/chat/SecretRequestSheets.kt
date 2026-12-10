package org.sheprd.remote.ui.chat

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import org.sheprd.vault.SecretValue
import org.sheprd.vault.VaultEntry
import org.sheprd.vault.VaultMismatch
import org.sheprd.vault.VaultProblem
import org.sheprd.vault.VaultRules
import org.sheprd.vault.VaultWording

/** One entry in "Choose from vault…", with every reason it was not offered on its own. */
internal data class VaultChoice(val entry: VaultEntry, val mismatches: Set<VaultMismatch>)

/** "Choose from vault…": every entry, matching ones first, each saying why it doesn't match. */
@Composable
internal fun ChooseFromVaultContent(key: String, choices: List<VaultChoice>, onPick: (VaultEntry) -> Unit) {
    Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text("Choose a value for $key", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
        Text(
            "It's sent as $key. Your fingerprint or face opens it.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        LazyColumn(Modifier.heightIn(max = 420.dp)) {
            items(choices, key = { it.entry.id }) { choice ->
                Column(
                    Modifier
                        .fillMaxWidth()
                        .clickable { onPick(choice.entry) }
                        .padding(vertical = 10.dp),
                ) {
                    Text(choice.entry.name, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Medium)
                    if (choice.entry.label.isNotBlank()) Text(choice.entry.label, style = MaterialTheme.typography.bodySmall)
                    val why = choice.mismatches.sorted().joinToString(", ") { VaultWording.mismatch(it) }
                    Text(
                        if (why.isEmpty()) "Matches this request" else "Not offered: $why",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                HorizontalDivider()
            }
        }
    }
}

/**
 * "Enter once": a password field that also takes multiple lines, and "Save to vault",
 * off by default. The caller keeps [value] only in memory.
 */
@Composable
internal fun EnterOnceContent(
    key: String,
    computer: String,
    value: String,
    onValueChange: (String) -> Unit,
    reveal: Boolean,
    onRevealChange: (Boolean) -> Unit,
    save: Boolean,
    onSaveChange: (Boolean) -> Unit,
    saveHint: String?,
    onSend: () -> Unit,
) {
    val problem = value.takeIf(String::isNotEmpty)?.let { VaultRules.valueProblem(SecretValue(it)) }
    val sendable = value.isNotEmpty() && problem != VaultProblem.VALUE_TOO_LARGE
    Column(Modifier.fillMaxWidth().padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("Enter $key once", style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Bold)
        Text(
            "Sent to ${computer.ifBlank { "the computer" }} and not kept on this phone unless you save it.",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        OutlinedTextField(
            value = value,
            onValueChange = onValueChange,
            modifier = Modifier.fillMaxWidth(),
            label = { Text("Value") },
            placeholder = { Text("Paste the secret") },
            visualTransformation = if (reveal) VisualTransformation.None else PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(
                capitalization = KeyboardCapitalization.None,
                autoCorrectEnabled = false,
                keyboardType = KeyboardType.Password,
            ),
            singleLine = false,
            minLines = 1,
            maxLines = 6,
            textStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
            isError = problem == VaultProblem.VALUE_TOO_LARGE,
            supportingText = if (problem == VaultProblem.VALUE_TOO_LARGE) {
                { Text("Too large: a secret holds at most 64 KiB.") }
            } else {
                null
            },
            trailingIcon = {
                IconButton(onClick = { onRevealChange(!reveal) }) {
                    Icon(
                        if (reveal) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility,
                        contentDescription = if (reveal) "Hide value" else "Show value",
                    )
                }
            },
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text("Save to vault", style = MaterialTheme.typography.bodyLarge)
                Text(
                    saveHint ?: "After it's written, keep it as $key for this computer.",
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Switch(checked = save, onCheckedChange = onSaveChange, enabled = saveHint == null)
        }
        Button(onClick = onSend, enabled = sendable, modifier = Modifier.fillMaxWidth()) { Text("Send") }
    }
}
