package org.sheprd.remote.ui.settings

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.Logout
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material.icons.rounded.VisibilityOff
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import org.sheprd.github.GitHubDeviceFlow
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineState
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.design.SettingsBannerCard
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsExpressiveGroup
import org.sheprd.remote.ui.design.SettingsFootnote
import org.sheprd.remote.ui.design.SettingsIconTile
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsSectionHeader
import org.sheprd.remote.ui.design.SettingsStatusPill
import org.sheprd.remote.ui.github.GitHubDeviceSignInSheet
import org.sheprd.remote.ui.theme.SheprdColors

@Composable
internal fun GitHubSettingsPage(
    fleet: FleetController,
    machines: List<MachineState>,
    settings: UserSettings,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
) {
    val activeLease by fleet.githubAuth.activeLease.collectAsState()
    val leaseIssue by fleet.githubAuth.lastLeaseIssue.collectAsState()
    val context = LocalContext.current

    var showDeviceSignIn by remember { mutableStateOf(false) }
    var showAdvanced by remember { mutableStateOf(settings.githubHost != "github.com") }
    var tokenInput by remember(settings.githubToken) { mutableStateOf(settings.githubToken) }
    var hostInput by remember(settings.githubHost) { mutableStateOf(settings.githubHost) }
    var showToken by remember { mutableStateOf(false) }

    val signedInOnPhone = settings.githubToken.isNotBlank()
    val advertisedLender = remember(machines, settings.githubHost) {
        val targetHost = settings.githubHost.ifBlank { "github.com" }
        machines.firstNotNullOfOrNull { m ->
            val acct = m.home?.githubHosts.orEmpty().firstOrNull { it.host.equals(targetHost, ignoreCase = true) }
            if (acct != null) m.computer.name to acct.login else null
        }
    }
    val lentComputerName = activeLease?.computerName ?: advertisedLender?.first
    val lentLogin = activeLease?.login?.takeIf { it.isNotBlank() } ?: advertisedLender?.second

    LazyColumn(
        modifier = Modifier
            .fillMaxSize()
            .imePadding(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        item(key = "account") {
            SettingsSectionHeader(title = settings.githubHost.ifBlank { "github.com" })
            SettingsExpressiveGroup {
                SettingsCardItem(position = SettingsItemPosition.FIRST) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        SettingsIconTile(
                            icon = if (!signedInOnPhone && lentComputerName != null) Icons.Rounded.Computer else Icons.Rounded.Code,
                            tint = when {
                                signedInOnPhone -> SheprdColors.StatusIdle
                                lentComputerName != null -> SettingsAccents.Computers
                                else -> SettingsAccents.GitHub
                            },
                            size = 44.dp,
                        )
                        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            val title = when {
                                signedInOnPhone && settings.githubLogin.isNotBlank() -> "@${settings.githubLogin}"
                                signedInOnPhone -> "Signed in on this phone"
                                lentComputerName != null && !lentLogin.isNullOrBlank() -> "Using @$lentLogin from $lentComputerName"
                                lentComputerName != null -> "Leased from $lentComputerName"
                                else -> "Not signed in"
                            }
                            val subtitle = when {
                                signedInOnPhone -> "Signed in directly on this phone"
                                lentComputerName != null -> "Borrowed automatically from your paired computer"
                                else -> "Sign in with a one-time code to read PRs, reviews, and issues."
                            }
                            Text(
                                text = title,
                                style = MaterialTheme.typography.titleSmall,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Text(
                                text = subtitle,
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        SettingsStatusPill(
                            text = when {
                                signedInOnPhone -> "Signed in"
                                lentComputerName != null -> "Leased"
                                else -> "Off"
                            },
                            color = when {
                                signedInOnPhone -> SheprdColors.StatusIdle
                                lentComputerName != null -> SettingsAccents.Computers
                                else -> MaterialTheme.colorScheme.onSurfaceVariant
                            },
                        )
                    }
                }

                SettingsCardItem(position = SettingsItemPosition.LAST) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 14.dp),
                        verticalArrangement = Arrangement.spacedBy(10.dp),
                    ) {
                        if (!signedInOnPhone) {
                            Button(
                                onClick = { showDeviceSignIn = true },
                                modifier = Modifier.fillMaxWidth(),
                                shape = RoundedCornerShape(14.dp),
                                contentPadding = PaddingValues(vertical = 13.dp),
                            ) {
                                Icon(Icons.Rounded.Key, contentDescription = null, modifier = Modifier.size(18.dp))
                                Spacer(Modifier.width(8.dp))
                                Text("Sign In with GitHub")
                            }
                        } else {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                OutlinedButton(
                                    onClick = {
                                        openWebLink(context, GitHubDeviceFlow.APPLICATIONS_URL, settings.linkOpening)
                                    },
                                    modifier = Modifier.weight(1f),
                                    shape = RoundedCornerShape(14.dp),
                                ) {
                                    Text("Review Access", maxLines = 1)
                                    Spacer(Modifier.width(4.dp))
                                    Icon(Icons.AutoMirrored.Rounded.OpenInNew, contentDescription = null, modifier = Modifier.size(15.dp))
                                }
                                FilledTonalButton(
                                    onClick = { fleet.githubAuth.signOut() },
                                    colors = ButtonDefaults.filledTonalButtonColors(
                                        containerColor = MaterialTheme.colorScheme.errorContainer,
                                        contentColor = MaterialTheme.colorScheme.onErrorContainer,
                                    ),
                                    shape = RoundedCornerShape(14.dp),
                                ) {
                                    Icon(Icons.AutoMirrored.Rounded.Logout, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Spacer(Modifier.width(6.dp))
                                    Text("Sign Out")
                                }
                            }
                        }
                    }
                }
            }
            SettingsFootnote(
                if (signedInOnPhone && lentComputerName != null) {
                    "This phone's sign-in comes first; $lentComputerName stays available as a fallback."
                } else if (signedInOnPhone) {
                    "Signing out deletes this phone's tokens. Revoke Sheprd anytime from GitHub Applications."
                } else if (lentComputerName != null) {
                    "Sign in on this phone to read pull requests and issues even when $lentComputerName is offline."
                } else {
                    "Uses GitHub's secure device sign-in with Sheprd's GitHub App — no passwords or manual tokens needed."
                },
            )
        }

        if (!signedInOnPhone && !leaseIssue.isNullOrBlank()) {
            item(key = "lease_issue") {
                Spacer(Modifier.height(6.dp))
                SettingsBannerCard(
                    icon = Icons.Rounded.WarningAmber,
                    tint = SettingsAccents.Warning,
                    title = "Computer token lease unavailable",
                    body = leaseIssue!!,
                    actionLabel = "Sign In on This Phone",
                    onAction = { showDeviceSignIn = true },
                )
            }
        }

        item(key = "advanced") {
            SettingsSectionHeader(title = "Enterprise & Advanced")
            SettingsCardItem(
                position = SettingsItemPosition.SINGLE,
                onClick = { showAdvanced = !showAdvanced },
            ) {
                Column(modifier = Modifier.fillMaxWidth()) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 14.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Column(modifier = Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                            Text(
                                text = "Custom Host or Personal Access Token",
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = "For GitHub Enterprise Server or manual PAT setup",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Icon(
                            imageVector = if (showAdvanced) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }

                    AnimatedVisibility(visible = showAdvanced) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
                            verticalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            OutlinedTextField(
                                value = hostInput,
                                onValueChange = { hostInput = it },
                                label = { Text("GitHub Host") },
                                placeholder = { Text("github.com") },
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            OutlinedTextField(
                                value = tokenInput,
                                onValueChange = { tokenInput = it },
                                label = { Text("Personal Access Token (ghp_…)") },
                                leadingIcon = { Icon(Icons.Rounded.Key, contentDescription = null) },
                                trailingIcon = {
                                    IconButton(onClick = { showToken = !showToken }) {
                                        Icon(
                                            imageVector = if (showToken) Icons.Rounded.VisibilityOff else Icons.Rounded.Visibility,
                                            contentDescription = if (showToken) "Hide token" else "Show token",
                                        )
                                    }
                                },
                                visualTransformation = if (showToken) VisualTransformation.None else PasswordVisualTransformation(),
                                singleLine = true,
                                modifier = Modifier.fillMaxWidth(),
                            )
                            Button(
                                onClick = {
                                    onUpdate {
                                        it.copy(
                                            githubHost = hostInput.trim().ifBlank { "github.com" },
                                            githubToken = tokenInput.trim(),
                                            githubRefreshToken = "",
                                            githubTokenExpiresAtMs = 0L,
                                        )
                                    }
                                    fleet.forgetMentionedPulls()
                                    fleet.refreshPullRequests()
                                    fleet.refreshIssues()
                                },
                                modifier = Modifier.fillMaxWidth(),
                                shape = RoundedCornerShape(14.dp),
                            ) {
                                Text("Save & Refresh GitHub")
                            }
                        }
                    }
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }

    if (showDeviceSignIn) {
        GitHubDeviceSignInSheet(
            fleet = fleet,
            onDismiss = { showDeviceSignIn = false },
        )
    }
}
