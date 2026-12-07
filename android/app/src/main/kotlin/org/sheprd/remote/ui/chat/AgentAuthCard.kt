package org.sheprd.remote.ui.chat

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Key
import androidx.compose.material.icons.filled.OpenInNew
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import org.sheprd.model.AuthPrompt
import org.sheprd.model.AuthState
import org.sheprd.model.ChatCommand

/**
 * Inline ACP agent sign-in card rendered inside [ChatScreen] whenever a remote
 * agent requires authentication (device-code flow, in-app Chrome Custom Tab
 * OAuth, or API key submission).
 */
@Composable
fun AgentAuthCard(
    auth: AuthPrompt,
    onCommand: (ChatCommand) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    var codeInput by remember(auth.agent) { mutableStateOf("") }
    var copiedCode by remember(auth.agent) { mutableStateOf(false) }

    fun copyToClipboard(text: String) {
        val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        clipboard?.setPrimaryClip(ClipData.newPlainText("Sheprd code", text))
        copiedCode = true
    }

    Card(
        modifier = modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 6.dp),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.secondaryContainer),
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Icon(Icons.Default.Key, contentDescription = null, modifier = Modifier.size(18.dp))
                    Text(
                        "Sign in to ${auth.agentName}",
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                if (auth.state is AuthState.InProgress) {
                    TextButton(onClick = { onCommand(ChatCommand.CancelAuth) }) {
                        Text("Cancel")
                    }
                }
            }

            when (val state = auth.state) {
                is AuthState.Required -> {
                    Text(state.message, style = MaterialTheme.typography.bodySmall)
                    AuthMethodButtons(auth, onSelect = { methodId ->
                        codeInput = ""
                        copiedCode = false
                        onCommand(ChatCommand.StartAuth(methodId))
                    })
                }

                is AuthState.InProgress -> {
                    Text(state.instructions, style = MaterialTheme.typography.bodySmall)
                    val userCode = state.userCode
                    if (!userCode.isNullOrBlank()) {
                        Surface(
                            color = MaterialTheme.colorScheme.surface,
                            shape = MaterialTheme.shapes.medium,
                            modifier = Modifier.fillMaxWidth(),
                            onClick = { copyToClipboard(userCode) },
                        ) {
                            Row(
                                modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    userCode,
                                    style = MaterialTheme.typography.titleMedium.copy(
                                        fontFamily = FontFamily.Monospace,
                                        fontWeight = FontWeight.Bold,
                                    ),
                                )
                                Row(verticalAlignment = Alignment.CenterVertically) {
                                    Icon(Icons.Default.ContentCopy, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(Modifier.width(4.dp))
                                    Text(if (copiedCode) "Copied" else "Copy", style = MaterialTheme.typography.labelMedium)
                                }
                            }
                        }
                    }

                    val url = state.url
                    if (!url.isNullOrBlank()) {
                        Button(
                            onClick = {
                                if (!userCode.isNullOrBlank()) copyToClipboard(userCode)
                                runCatching {
                                    CustomTabsIntent.Builder().build().launchUrl(context, Uri.parse(url))
                                }
                            },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Icon(Icons.Default.OpenInNew, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("Open Sign-In Page")
                        }
                    }

                    if (state.expectsCode) {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            OutlinedTextField(
                                value = codeInput,
                                onValueChange = { codeInput = it },
                                modifier = Modifier.weight(1f),
                                singleLine = true,
                                placeholder = { Text(state.codeLabel ?: "Code or API key") },
                                visualTransformation = PasswordVisualTransformation(),
                            )
                            Button(
                                onClick = {
                                    val trimmed = codeInput.trim()
                                    if (trimmed.isNotEmpty()) {
                                        codeInput = ""
                                        onCommand(ChatCommand.SubmitAuthCode(trimmed))
                                    }
                                },
                                enabled = codeInput.isNotBlank(),
                            ) {
                                Text("Submit")
                            }
                        }
                    } else if (url.isNullOrBlank() && userCode.isNullOrBlank()) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                            Text("Waiting for sign-in link…", style = MaterialTheme.typography.bodySmall)
                        }
                    }
                }

                is AuthState.Failed -> {
                    Text(
                        state.message,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                    AuthMethodButtons(auth, onSelect = { methodId ->
                        codeInput = ""
                        copiedCode = false
                        onCommand(ChatCommand.StartAuth(methodId))
                    })
                }
            }
        }
    }
}

@Composable
private fun AuthMethodButtons(
    auth: AuthPrompt,
    onSelect: (String) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        auth.methods.forEach { method ->
            FilledTonalButton(
                onClick = { onSelect(method.id) },
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.fillMaxWidth()) {
                    Text(method.name, style = MaterialTheme.typography.labelLarge)
                    method.description?.let { desc ->
                        Text(desc, style = MaterialTheme.typography.bodySmall)
                    }
                }
            }
        }
    }
}
