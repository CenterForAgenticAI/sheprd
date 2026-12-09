package org.sheprd.remote.ui.settings.vault

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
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
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import kotlinx.coroutines.delay
import org.sheprd.remote.ui.settings.SettingsCardItem
import org.sheprd.remote.ui.settings.SettingsItemPosition
import org.sheprd.vault.SecretValue

/** How long a shown value stays on screen. */
internal const val VAULT_REVEAL_SECONDS = 30

/** The value as a password field: typing replaces it; an empty field on an edit keeps the sealed value. */
@Composable
internal fun VaultValueField(value: String, isNew: Boolean, error: String?, enabled: Boolean, onValueChange: (String) -> Unit) {
    OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        modifier = Modifier.fillMaxWidth(),
        label = { Text(if (isNew) "Value" else "New value") },
        placeholder = { Text(if (isNew) "Paste the secret" else "Leave empty to keep the current value") },
        visualTransformation = PasswordVisualTransformation(),
        keyboardOptions = KeyboardOptions(
            capitalization = KeyboardCapitalization.None,
            autoCorrectEnabled = false,
            keyboardType = KeyboardType.Password,
            // Multi-line: Return adds a line, for SSH keys and PEM blocks.
            imeAction = ImeAction.Default,
        ),
        textStyle = MaterialTheme.typography.bodyLarge.copy(fontFamily = FontFamily.Monospace),
        isError = error != null,
        supportingText = error?.let { { Text(it) } },
        enabled = enabled,
        singleLine = false,
        maxLines = 6,
    )
}

/**
 * Shows the sealed value after one biometric prompt, for [VAULT_REVEAL_SECONDS],
 * then hides it again; leaving the app hides it at once. There is no copy button,
 * and the text is not selectable.
 */
@Composable
internal fun VaultRevealCard(waiting: Boolean, enabled: Boolean, onReveal: ((SecretValue) -> Unit) -> Unit) {
    var revealed by remember { mutableStateOf<SecretValue?>(null) }
    var secondsLeft by remember { mutableIntStateOf(0) }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { revealed = null }
    LaunchedEffect(revealed) {
        if (revealed == null) return@LaunchedEffect
        secondsLeft = VAULT_REVEAL_SECONDS
        while (secondsLeft > 0) {
            delay(1_000)
            secondsLeft -= 1
        }
        revealed = null
    }

    SettingsCardItem(position = SettingsItemPosition.SINGLE) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            val shown = revealed
            if (shown == null) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text("Current value", style = MaterialTheme.typography.bodyLarge)
                        Text(
                            if (waiting) "Waiting for your fingerprint or face…" else "Hidden. Showing it asks for your fingerprint or face.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    FilledTonalButton(onClick = { onReveal { revealed = it } }, enabled = enabled && !waiting) {
                        if (waiting) {
                            CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                        } else {
                            Icon(Icons.Rounded.Visibility, contentDescription = null, modifier = Modifier.size(18.dp))
                        }
                        Spacer(Modifier.size(8.dp))
                        Text("Show")
                    }
                }
            } else {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        "Hides in $secondsLeft s",
                        modifier = Modifier.weight(1f),
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.primary,
                    )
                    TextButton(onClick = { revealed = null }) {
                        Icon(Icons.Rounded.VisibilityOff, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(Modifier.size(6.dp))
                        Text("Hide")
                    }
                }
                // The whole value, however long (a PEM key runs to dozens of lines), scrolled in its own area.
                Text(
                    shown.text,
                    modifier = Modifier.fillMaxWidth().heightIn(max = 280.dp).verticalScroll(rememberScrollState()),
                    style = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
                )
            }
        }
    }
}
