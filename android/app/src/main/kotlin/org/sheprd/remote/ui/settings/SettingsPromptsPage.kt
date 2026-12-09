package org.sheprd.remote.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Restore
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import org.sheprd.github.IssueWorktrees
import org.sheprd.model.TextShortcut
import org.sheprd.model.TextShortcuts
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsSectionHeader

/**
 * Prompts Sheprd fills in for the person, such as the first prompt of an agent started from a
 * GitHub issue. They are kept with the text shortcuts, so every paired computer and phone shares them.
 */
@Composable
internal fun PromptsSettingsPage(
    settings: UserSettings,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
) {
    val saved = settings.shortcuts.issuePromptTemplate
    var draft by remember { mutableStateOf(saved) }
    // Set while the person has unsaved text here, so a template synced from another device
    // never overwrites it; an untouched field follows the synced one.
    var editing by remember { mutableStateOf(false) }
    LaunchedEffect(saved) {
        if (!editing) draft = saved
    }
    val changed = draft.trim() != saved.trim()
    // Computers keep at most MAX_COUNT shortcuts, the template included: a new custom template
    // needs a free slot, while the default (blank) needs none.
    val needsSlot = !settings.shortcuts.hasCustomIssuePrompt &&
        draft.isNotBlank() && draft.trim() != TextShortcut.DEFAULT_ISSUE_PROMPT
    val full = needsSlot && settings.shortcuts.shortcuts.size >= TextShortcuts.MAX_COUNT
    val preview = IssueWorktrees.issuePrompt(
        number = 1408,
        repository = "sheprd-labs/sheprd",
        url = "https://github.com/sheprd-labs/sheprd/issues/1408",
        template = draft.ifBlank { TextShortcut.DEFAULT_ISSUE_PROMPT },
    )

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .imePadding(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        item(key = "issue_prompt") {
            SettingsSectionHeader(title = "Agent From an Issue")
            SettingsCardItem(position = SettingsItemPosition.SINGLE) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Text(
                        "The first prompt of an agent you start from a GitHub issue. You can still edit it before creating the worktree.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    OutlinedTextField(
                        value = draft,
                        onValueChange = {
                            draft = it.take(TextShortcut.MAX_TEXT)
                            editing = true
                        },
                        label = { Text("Issue prompt") },
                        minLines = 3,
                        maxLines = 8,
                        textStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace),
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Text(
                        "{number}, {repository}, and {url} are replaced by the issue's number, repository, and link. " +
                            "The issue's title and text are never included. A blank prompt uses the default.",
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (full) {
                        Text(
                            "All ${TextShortcuts.MAX_COUNT} shortcut slots are in use. Delete a text shortcut in Chats & Shortcuts to save a custom prompt.",
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.error,
                        )
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.End,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        TextButton(
                            enabled = settings.shortcuts.hasCustomIssuePrompt || changed,
                            onClick = {
                                draft = TextShortcut.DEFAULT_ISSUE_PROMPT
                                editing = false
                                onUpdate { s -> s.copy(shortcuts = s.shortcuts.withIssuePrompt(null, System.currentTimeMillis())) }
                            },
                        ) {
                            Icon(Icons.Rounded.Restore, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text("Reset to Default")
                        }
                        Spacer(Modifier.width(8.dp))
                        FilledTonalButton(
                            enabled = changed && !full,
                            onClick = {
                                val text = draft
                                editing = false
                                onUpdate { s -> s.copy(shortcuts = s.shortcuts.withIssuePrompt(text, System.currentTimeMillis())) }
                            },
                        ) {
                            Icon(Icons.Rounded.Check, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(6.dp))
                            Text(if (changed) "Save" else "Saved")
                        }
                    }
                }
            }
        }

        item(key = "issue_prompt_preview") {
            SettingsSectionHeader(title = "Preview")
            SettingsCardItem(position = SettingsItemPosition.SINGLE) {
                Text(
                    preview,
                    style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                )
            }
        }
    }
}
