package org.sheprd.remote.ui.settings.vault

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material3.Checkbox
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.sheprd.remote.ui.settings.SettingsAccents
import org.sheprd.remote.ui.settings.SettingsCardItem
import org.sheprd.remote.ui.settings.SettingsExpressiveGroup
import org.sheprd.remote.ui.settings.SettingsFootnote
import org.sheprd.remote.ui.settings.SettingsItemPosition
import org.sheprd.remote.ui.settings.SettingsSwitchRow
import org.sheprd.remote.ui.settings.settingsPositionFor
import org.sheprd.vault.VaultScope

/** Edits who a secret may be offered to: any computer, chosen paired computers, and repositories. */
@Composable
internal fun VaultScopeSection(
    scope: VaultScope,
    computers: List<VaultComputer>,
    enabled: Boolean,
    repositoryInput: String,
    onRepositoryInput: (String) -> Unit,
    onChange: (VaultScope) -> Unit,
) {
    SettingsExpressiveGroup {
        SettingsSwitchRow(
            icon = Icons.Rounded.Computer,
            tint = SettingsAccents.Computers,
            title = "Any computer",
            subtitle = "Offer it to every computer paired with this phone.",
            checked = scope.anyComputer,
            position = SettingsItemPosition.SINGLE,
            enabled = enabled,
            onCheckedChange = { onChange(scope.copy(anyComputer = it)) },
        )
    }
    if (!scope.anyComputer) {
        // Keep ids of computers no longer paired visible, so they can be removed on purpose.
        val known = computers.map { it.device }.toSet()
        val rows = computers + scope.computers.filterNot { it in known }.map { VaultComputer(it, "Unpaired computer") }
        if (rows.isEmpty()) {
            SettingsFootnote("No paired computers yet.")
        } else {
            SettingsExpressiveGroup {
                rows.forEachIndexed { index, computer ->
                    val checked = computer.device in scope.computers
                    SettingsCardItem(
                        position = settingsPositionFor(index, rows.size),
                        onClick = if (enabled) {
                            { onChange(scope.copy(computers = toggle(scope.computers, computer.device))) }
                        } else {
                            null
                        },
                    ) {
                        Row(
                            modifier = Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 2.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Checkbox(checked = checked, onCheckedChange = null, enabled = enabled, modifier = Modifier.padding(12.dp))
                            Text(computer.name, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f))
                        }
                    }
                }
            }
        }
    }
    RepositoryList(
        repositories = scope.repositories,
        input = repositoryInput,
        enabled = enabled,
        onInput = onRepositoryInput,
        onAdd = {
            onChange(VaultFormatting.withPendingRepository(scope, repositoryInput))
            onRepositoryInput("")
        },
        onChange = { onChange(scope.copy(repositories = it)) },
    )
}

/** The repositories a secret is limited to; [input] is held by the editor so Save sees it too. */
@Composable
private fun RepositoryList(
    repositories: List<String>,
    input: String,
    enabled: Boolean,
    onInput: (String) -> Unit,
    onAdd: () -> Unit,
    onChange: (List<String>) -> Unit,
) {
    fun add() {
        if (input.isNotBlank()) onAdd()
    }
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        repositories.forEachIndexed { index, url ->
            SettingsCardItem(position = settingsPositionFor(index, repositories.size)) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(
                        url,
                        modifier = Modifier.weight(1f),
                        style = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                    IconButton(onClick = { onChange(repositories - url) }, enabled = enabled) {
                        Icon(Icons.Rounded.Close, contentDescription = "Remove $url")
                    }
                }
            }
        }
        OutlinedTextField(
            value = input,
            onValueChange = onInput,
            modifier = Modifier.fillMaxWidth().padding(top = 6.dp),
            label = { Text("Repository URL") },
            placeholder = { Text("https://github.com/org/app") },
            singleLine = true,
            enabled = enabled,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Done, autoCorrectEnabled = false),
            keyboardActions = KeyboardActions(onDone = { add() }),
            trailingIcon = {
                IconButton(onClick = { add() }, enabled = enabled && input.isNotBlank()) {
                    Icon(Icons.Rounded.Add, contentDescription = "Add repository")
                }
            },
            supportingText = {
                Text(
                    if (repositories.isEmpty()) {
                        "Optional: offer it only in chats for these repositories."
                    } else {
                        "Offered only in chats for these repositories."
                    },
                )
            },
        )
    }
}

private fun toggle(list: List<String>, item: String): List<String> = if (item in list) list - item else list + item
