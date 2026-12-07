package org.sheprd.remote.ui.github

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Schedule
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import org.sheprd.github.GitHubDeviceFlow
import org.sheprd.model.LinkOpening
import org.sheprd.remote.R
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.GitHubDeviceSignInState
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.theme.SheprdColors

/**
 * Seamless GitHub Device Flow sign-in sheet using Sheprd's GitHub App, matching
 * `ios/SheprdRemote/Views/GitHub/GitHubSignInSheetView.swift`.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun GitHubDeviceSignInSheet(
    fleet: FleetController,
    onDismiss: () -> Unit,
) {
    val state by fleet.githubAuth.deviceSignIn.collectAsState()
    val context = LocalContext.current
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var copiedCode by remember { mutableStateOf(false) }
    var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }

    LaunchedEffect(Unit) {
        if (state is GitHubDeviceSignInState.Idle) {
            fleet.githubAuth.startDeviceSignIn()
        }
    }

    LaunchedEffect(state) {
        if (state is GitHubDeviceSignInState.Waiting) {
            while (true) {
                nowMs = System.currentTimeMillis()
                delay(1000L)
            }
        }
    }

    DisposableEffect(Unit) {
        onDispose {
            if (fleet.githubAuth.deviceSignIn.value !is GitHubDeviceSignInState.SignedIn) {
                fleet.githubAuth.cancelDeviceSignIn()
            } else {
                fleet.githubAuth.cancelDeviceSignIn()
            }
        }
    }

    fun copyToClipboard(code: String) {
        val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        cm?.setPrimaryClip(ClipData.newPlainText("GitHub device code", code))
        copiedCode = true
    }

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .navigationBarsPadding()
                .padding(horizontal = 24.dp, vertical = 8.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            when (val s = state) {
                is GitHubDeviceSignInState.SignedIn -> {
                    Box(
                        modifier = Modifier
                            .size(76.dp)
                            .clip(CircleShape)
                            .background(SheprdColors.StatusIdle.copy(alpha = 0.14f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.CheckCircle,
                            contentDescription = null,
                            tint = SheprdColors.StatusIdle,
                            modifier = Modifier.size(44.dp),
                        )
                    }
                    Text(
                        text = "Signed in as @${s.login}",
                        style = MaterialTheme.typography.headlineSmall,
                        fontWeight = FontWeight.SemiBold,
                        textAlign = TextAlign.Center,
                    )
                    Text(
                        text = "Your pull requests, reviews, checks, and issues now load directly from GitHub on this phone.",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                    Button(
                        onClick = onDismiss,
                        modifier = Modifier.fillMaxWidth(),
                        shape = RoundedCornerShape(16.dp),
                        contentPadding = PaddingValues(vertical = 14.dp),
                    ) {
                        Text("Done")
                    }
                    TextButton(
                        onClick = { openWebLink(context, GitHubDeviceFlow.INSTALL_URL, LinkOpening.IN_APP) },
                    ) {
                        Text("Install Sheprd on GitHub Organizations")
                        Spacer(Modifier.width(6.dp))
                        Icon(Icons.AutoMirrored.Rounded.OpenInNew, contentDescription = null, modifier = Modifier.size(16.dp))
                    }
                }

                else -> {
                    val isError = s is GitHubDeviceSignInState.Expired ||
                        s is GitHubDeviceSignInState.Denied ||
                        s is GitHubDeviceSignInState.Failed
                    val accent = if (isError) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary

                    Box(
                        modifier = Modifier
                            .size(72.dp)
                            .clip(CircleShape)
                            .background(accent.copy(alpha = 0.12f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        when (s) {
                            is GitHubDeviceSignInState.Expired -> Icon(
                                imageVector = Icons.Rounded.Schedule,
                                contentDescription = null,
                                tint = accent,
                                modifier = Modifier.size(34.dp),
                            )
                            is GitHubDeviceSignInState.Denied,
                            is GitHubDeviceSignInState.Failed,
                            -> Icon(
                                imageVector = Icons.Rounded.ErrorOutline,
                                contentDescription = null,
                                tint = accent,
                                modifier = Modifier.size(34.dp),
                            )
                            else -> Icon(
                                painter = painterResource(R.drawable.ic_github_mark),
                                contentDescription = null,
                                tint = accent,
                                modifier = Modifier.size(34.dp),
                            )
                        }
                    }

                    val (headline, detail) = when (s) {
                        is GitHubDeviceSignInState.Expired ->
                            "This code expired" to "Device codes last 15 minutes. Request a new code and enter it on GitHub."
                        is GitHubDeviceSignInState.Denied ->
                            "Sign-in canceled" to "Authorization was declined on GitHub. Nothing was saved on this phone."
                        is GitHubDeviceSignInState.Failed ->
                            "Could not sign in" to s.message
                        else ->
                            "Sign in to GitHub" to "Tap below to copy this code and open GitHub. Paste it once to approve — Sheprd finishes signing in automatically."
                    }

                    Text(
                        text = headline,
                        style = MaterialTheme.typography.headlineSmall,
                        fontWeight = FontWeight.SemiBold,
                        textAlign = TextAlign.Center,
                    )
                    Text(
                        text = detail,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )

                    val shownCode = when (s) {
                        is GitHubDeviceSignInState.Waiting -> s.userCode
                        is GitHubDeviceSignInState.Expired -> s.lastCode
                        is GitHubDeviceSignInState.Failed -> s.lastCode
                        else -> null
                    }
                    val activeWaiting = s as? GitHubDeviceSignInState.Waiting

                    Surface(
                        modifier = Modifier.fillMaxWidth(),
                        shape = RoundedCornerShape(20.dp),
                        color = MaterialTheme.colorScheme.surfaceContainerHigh,
                        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f)),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 20.dp, vertical = 16.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            if (shownCode != null) {
                                Text(
                                    text = shownCode,
                                    fontFamily = FontFamily.Monospace,
                                    fontWeight = FontWeight.Bold,
                                    fontSize = 26.sp,
                                    letterSpacing = 3.sp,
                                    textDecoration = if (s is GitHubDeviceSignInState.Expired) TextDecoration.LineThrough else null,
                                    color = if (isError) {
                                        MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.55f)
                                    } else {
                                        MaterialTheme.colorScheme.onSurface
                                    },
                                )
                            } else {
                                Row(
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                                ) {
                                    CircularProgressIndicator(modifier = Modifier.size(22.dp), strokeWidth = 2.5.dp)
                                    Text(
                                        text = "Getting code from GitHub…",
                                        style = MaterialTheme.typography.bodyMedium,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }

                            if (activeWaiting != null) {
                                FilledTonalIconButton(onClick = { copyToClipboard(activeWaiting.userCode) }) {
                                    Icon(
                                        imageVector = if (copiedCode) Icons.Rounded.Check else Icons.Rounded.ContentCopy,
                                        contentDescription = "Copy code",
                                    )
                                }
                            }
                        }
                    }

                    if (activeWaiting != null) {
                        val remainingSec = ((activeWaiting.expiresAtMs - nowMs) / 1000L).coerceAtLeast(0L)
                        val mins = remainingSec / 60L
                        val secs = remainingSec % 60L
                        val countdown = "%d:%02d".format(mins, secs)

                        Surface(
                            modifier = Modifier.fillMaxWidth(),
                            shape = RoundedCornerShape(14.dp),
                            color = MaterialTheme.colorScheme.surfaceContainer,
                        ) {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(horizontal = 14.dp, vertical = 11.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                                Text(
                                    text = if (activeWaiting.openedBrowser) {
                                        "Waiting for approval on GitHub…"
                                    } else {
                                        "Ready to approve on GitHub"
                                    },
                                    style = MaterialTheme.typography.bodySmall,
                                    modifier = Modifier.weight(1f),
                                )
                                Text(
                                    text = countdown,
                                    style = MaterialTheme.typography.labelSmall,
                                    fontFamily = FontFamily.Monospace,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }

                        val openGitHub = {
                            copyToClipboard(activeWaiting.userCode)
                            fleet.githubAuth.markBrowserOpened()
                            openWebLink(context, activeWaiting.verificationUri, LinkOpening.IN_APP)
                        }

                        if (activeWaiting.openedBrowser) {
                            FilledTonalButton(
                                onClick = openGitHub,
                                modifier = Modifier.fillMaxWidth(),
                                shape = RoundedCornerShape(16.dp),
                                contentPadding = PaddingValues(vertical = 14.dp),
                            ) {
                                Icon(Icons.AutoMirrored.Rounded.OpenInNew, contentDescription = null, modifier = Modifier.size(18.dp))
                                Spacer(Modifier.width(8.dp))
                                Text("Reopen GitHub")
                            }
                        } else {
                            Button(
                                onClick = openGitHub,
                                modifier = Modifier.fillMaxWidth(),
                                shape = RoundedCornerShape(16.dp),
                                contentPadding = PaddingValues(vertical = 14.dp),
                            ) {
                                Icon(Icons.AutoMirrored.Rounded.OpenInNew, contentDescription = null, modifier = Modifier.size(18.dp))
                                Spacer(Modifier.width(8.dp))
                                Text("Copy Code & Open GitHub")
                            }
                        }
                        Text(
                            text = activeWaiting.verificationUri.removePrefix("https://"),
                            style = MaterialTheme.typography.labelSmall,
                            fontFamily = FontFamily.Monospace,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else if (isError) {
                        Button(
                            onClick = {
                                copiedCode = false
                                fleet.githubAuth.startDeviceSignIn()
                            },
                            modifier = Modifier.fillMaxWidth(),
                            shape = RoundedCornerShape(16.dp),
                            contentPadding = PaddingValues(vertical = 14.dp),
                        ) {
                            Icon(Icons.Rounded.Refresh, contentDescription = null, modifier = Modifier.size(18.dp))
                            Spacer(Modifier.width(8.dp))
                            Text(if (s is GitHubDeviceSignInState.Expired) "Get a New Code" else "Try Again")
                        }
                    }

                    OutlinedButton(
                        onClick = onDismiss,
                        modifier = Modifier.fillMaxWidth(),
                        shape = RoundedCornerShape(16.dp),
                    ) {
                        Text("Cancel")
                    }
                }
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}
