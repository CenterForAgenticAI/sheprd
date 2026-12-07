package org.sheprd.remote.ui.deploy

import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Bolt
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.OpenInNew
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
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
import org.sheprd.deploy.ArchFilter
import org.sheprd.deploy.BootstrapStepState
import org.sheprd.deploy.CodingAgentChoice
import org.sheprd.deploy.DropletSummary
import org.sheprd.deploy.ProviderOAuthAvailability
import org.sheprd.deploy.ServerDeployStep
import org.sheprd.deploy.ServerPreset
import org.sheprd.deploy.ServerProvider
import org.sheprd.remote.deploy.ServerDeployController

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ServerDeploySheet(
    controller: ServerDeployController,
    onDismiss: () -> Unit,
) {
    val ui by controller.ui.collectAsState()
    val context = LocalContext.current
    var showAllSizes by remember { mutableStateOf(false) }
    var showOptions by remember { mutableStateOf(false) }
    var showTokenFallback by remember { mutableStateOf(false) }
    var sizeFilter by remember { mutableStateOf("") }
    var confirmingDestroy by remember { mutableStateOf<DropletSummary?>(null) }

    LaunchedEffect(Unit) {
        controller.loadSavedTokenIfNeeded()
    }

    ModalBottomSheet(onDismissRequest = onDismiss) {
        LazyColumn(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 20.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Column(Modifier.weight(1f)) {
                        Text(
                            "Deploy Sheprd Server",
                            style = MaterialTheme.typography.titleLarge,
                            fontWeight = FontWeight.Bold,
                        )
                        Text(
                            "Full Sheprd + private relay on DigitalOcean, Hetzner, Linode, or Vultr in ~2 min.",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    IconButton(onClick = onDismiss) {
                        Icon(Icons.Default.Close, contentDescription = "Close")
                    }
                }
            }

            // Live named-step progress
            ui.activeStep?.let { step ->
                item {
                    Card(
                        modifier = Modifier.fillMaxWidth(),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.primaryContainer),
                    ) {
                        Column(
                            modifier = Modifier.padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                Text(
                                    step.title,
                                    style = MaterialTheme.typography.titleSmall,
                                    fontWeight = FontWeight.SemiBold,
                                )
                                Text(
                                    "${ui.elapsedSeconds}s",
                                    style = MaterialTheme.typography.labelMedium,
                                    fontFamily = FontFamily.Monospace,
                                )
                            }
                            LinearProgressIndicator(
                                progress = { step.progress },
                                modifier = Modifier.fillMaxWidth(),
                            )
                            val detail = when (step) {
                                is ServerDeployStep.BootingAndInstalling -> "${step.ip} · ${step.relayUrl}"
                                is ServerDeployStep.WaitingForServer -> "${step.ip} · ${step.relayUrl}"
                                else -> null
                            }
                            if (detail != null) {
                                Text(detail, style = MaterialTheme.typography.bodySmall)
                            }
                            step.bootstrapStatus?.steps?.takeIf { it.isNotEmpty() }?.let { steps ->
                                Column(
                                    verticalArrangement = Arrangement.spacedBy(4.dp),
                                    modifier = Modifier.padding(top = 4.dp),
                                ) {
                                    steps.forEach { item ->
                                        val state = item.parsedState
                                        Row(
                                            verticalAlignment = Alignment.CenterVertically,
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        ) {
                                            when (state) {
                                                BootstrapStepState.DONE -> Icon(
                                                    Icons.Default.CheckCircle,
                                                    contentDescription = null,
                                                    modifier = Modifier.size(14.dp),
                                                    tint = MaterialTheme.colorScheme.primary,
                                                )
                                                BootstrapStepState.RUNNING -> CircularProgressIndicator(
                                                    modifier = Modifier.size(14.dp),
                                                    strokeWidth = 2.dp,
                                                )
                                                BootstrapStepState.FAILED -> Icon(
                                                    Icons.Default.Close,
                                                    contentDescription = null,
                                                    modifier = Modifier.size(14.dp),
                                                    tint = MaterialTheme.colorScheme.error,
                                                )
                                                BootstrapStepState.PENDING, BootstrapStepState.UNKNOWN -> Text(
                                                    "○",
                                                    style = MaterialTheme.typography.labelSmall,
                                                    color = MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.6f),
                                                )
                                            }
                                            Text(
                                                item.label,
                                                style = MaterialTheme.typography.bodySmall,
                                                fontWeight = if (state == BootstrapStepState.RUNNING) FontWeight.SemiBold else FontWeight.Normal,
                                                color = when (state) {
                                                    BootstrapStepState.FAILED -> MaterialTheme.colorScheme.error
                                                    BootstrapStepState.RUNNING -> MaterialTheme.colorScheme.onPrimaryContainer
                                                    else -> MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.78f)
                                                },
                                            )
                                        }
                                    }
                                }
                            }
                            TextButton(onClick = { controller.cancelDeploy() }) {
                                Text("Cancel deploy")
                            }
                        }
                    }
                }
            }

            // Completion card
            ui.completedServerName?.let { readyName ->
                item {
                    Card(
                        modifier = Modifier.fillMaxWidth(),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.secondaryContainer),
                    ) {
                        Column(
                            modifier = Modifier.padding(16.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Row(
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                Icon(
                                    Icons.Default.CheckCircle,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.primary,
                                )
                                Text(
                                    "$readyName is live!",
                                    style = MaterialTheme.typography.titleMedium,
                                    fontWeight = FontWeight.Bold,
                                )
                            }
                            ui.completedRelayUrl?.let { relay ->
                                Text(
                                    "Paired over your private relay ($relay). Ready to manage from Home.",
                                    style = MaterialTheme.typography.bodySmall,
                                )
                            }
                            Button(onClick = onDismiss) {
                                Text("Done — Open Home")
                            }
                        }
                    }
                }
            }

            // Error banner
            ui.errorMessage?.let { err ->
                item {
                    Card(
                        modifier = Modifier.fillMaxWidth(),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer),
                    ) {
                        Text(
                            err,
                            modifier = Modifier.padding(12.dp),
                            color = MaterialTheme.colorScheme.onErrorContainer,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
            }

            // Cloud provider picker
            item {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Cloud Provider", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        ServerProvider.entries.forEach { p ->
                            FilterChip(
                                selected = ui.provider == p,
                                onClick = {
                                    if (!ui.isDeploying) {
                                        controller.selectProvider(p)
                                    }
                                },
                                label = { Text(p.displayName) },
                            )
                        }
                    }
                }
            }

            // Provider Account section (in-app OAuth primary when ready, API token fallback)
            item {
                val provider = ui.provider
                val avail = ui.oauthAvailability
                val showTokenFields = showTokenFallback || avail !is ProviderOAuthAvailability.Ready
                Card(
                    modifier = Modifier.fillMaxWidth(),
                    colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                ) {
                    Column(
                        modifier = Modifier.padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            "${provider.displayName} Account",
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                        )
                        if (ui.tokenSaved) {
                            Text(
                                if (ui.signedInWithOAuth) {
                                    "Signed in to ${provider.displayName} (OAuth)."
                                } else {
                                    "API token saved encrypted in Android Keystore."
                                },
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                FilledTonalButton(
                                    onClick = { controller.refreshCatalog() },
                                    enabled = !ui.loadingCatalog && !ui.isDeploying,
                                ) {
                                    if (ui.loadingCatalog) {
                                        CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                                    } else {
                                        Text("Refresh")
                                    }
                                }
                                OutlinedButton(
                                    onClick = { controller.forgetToken() },
                                    enabled = !ui.isDeploying,
                                ) {
                                    Text("Sign Out")
                                }
                            }
                        } else {
                            when (avail) {
                                is ProviderOAuthAvailability.Ready -> {
                                    Text(
                                        "Sign in right inside Sheprd — no API tokens to copy or paste.",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                    if (ui.signingIn) {
                                        Row(
                                            modifier = Modifier.fillMaxWidth(),
                                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                                            verticalAlignment = Alignment.CenterVertically,
                                        ) {
                                            Button(
                                                onClick = {},
                                                modifier = Modifier.weight(1f),
                                                enabled = false,
                                            ) {
                                                CircularProgressIndicator(modifier = Modifier.size(16.dp), strokeWidth = 2.dp)
                                                Text(" Signing in…")
                                            }
                                            OutlinedButton(onClick = { controller.cancelSignIn() }) {
                                                Text("Cancel")
                                            }
                                        }
                                    } else {
                                        Button(
                                            onClick = { controller.signInWithOAuth(context) },
                                            modifier = Modifier.fillMaxWidth(),
                                            enabled = !ui.isDeploying,
                                        ) {
                                            Text("Sign in with ${provider.displayName}")
                                        }
                                    }
                                }
                                is ProviderOAuthAvailability.NeedsClientId -> {
                                    Text(
                                        "OAuth ready — register a ${provider.displayName} OAuth app and configure its client ID, or use an API token below.",
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                    OutlinedButton(
                                        onClick = {
                                            runCatching {
                                                context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(avail.appsUrl)))
                                            }
                                        },
                                    ) {
                                        Icon(Icons.Default.OpenInNew, contentDescription = null, modifier = Modifier.size(16.dp))
                                        Text(" Open ${provider.displayName} OAuth Apps")
                                    }
                                }
                                is ProviderOAuthAvailability.Unsupported -> {
                                    Text(
                                        provider.tokenHint,
                                        style = MaterialTheme.typography.bodySmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                        }

                        if (avail is ProviderOAuthAvailability.Ready) {
                            Row(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .clickable(enabled = !ui.isDeploying) { showTokenFallback = !showTokenFallback }
                                    .padding(vertical = 2.dp),
                                horizontalArrangement = Arrangement.SpaceBetween,
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Text(
                                    "Or use an API token",
                                    style = MaterialTheme.typography.labelMedium,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                Icon(
                                    if (showTokenFallback) Icons.Default.ExpandLess else Icons.Default.ExpandMore,
                                    contentDescription = null,
                                )
                            }
                        }

                        if (showTokenFields && !(ui.tokenSaved && avail !is ProviderOAuthAvailability.Ready)) {
                            OutlinedTextField(
                                value = ui.token,
                                onValueChange = controller::updateToken,
                                modifier = Modifier.fillMaxWidth(),
                                singleLine = true,
                                enabled = !ui.isDeploying,
                                placeholder = { Text(provider.tokenPlaceholder) },
                                visualTransformation = PasswordVisualTransformation(),
                            )
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                horizontalArrangement = Arrangement.spacedBy(8.dp),
                            ) {
                                FilledTonalButton(
                                    onClick = { controller.saveTokenAndRefresh() },
                                    enabled = !ui.loadingCatalog && !ui.isDeploying && ui.token.isNotBlank(),
                                ) {
                                    Text("Save & Load Sizes")
                                }
                                OutlinedButton(
                                    onClick = {
                                        runCatching {
                                            context.startActivity(
                                                Intent(Intent.ACTION_VIEW, Uri.parse(provider.tokensUrl)),
                                            )
                                        }
                                    },
                                ) {
                                    Icon(Icons.Default.OpenInNew, contentDescription = null, modifier = Modifier.size(16.dp))
                                    Text(" Get Token")
                                }
                            }
                        }
                    }
                }
            }

            // Beefy Presets + optional Hetzner ARM64/x86 toggle + All Sizes
            item {
                val provider = ui.provider
                val arch = ui.archFilter
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (provider.supportsArchChoice) {
                        Text("Architecture", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            ArchFilter.entries.forEach { option ->
                                FilterChip(
                                    selected = arch == option,
                                    onClick = { if (!ui.isDeploying) controller.selectArchFilter(option) },
                                    label = { Text(option.label) },
                                )
                            }
                        }
                    }
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            "Server Size (${provider.displayName})",
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                        )
                        TextButton(
                            onClick = { showAllSizes = !showAllSizes },
                            enabled = !ui.isDeploying,
                        ) {
                            Text(if (showAllSizes) "Hide all sizes" else "All sizes (${ui.availableSizes.size})")
                            Icon(
                                if (showAllSizes) Icons.Default.ExpandLess else Icons.Default.ExpandMore,
                                contentDescription = null,
                            )
                        }
                    }
                    FlowRow(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        ServerPreset.entries.forEach { preset ->
                            val slug = preset.slugFor(provider, arch)
                            val fb = preset.fallbackSize(provider, arch)
                            val selected = ui.selectedSizeSlug == slug
                            Card(
                                modifier = Modifier
                                    .clickable(enabled = !ui.isDeploying) { controller.selectPreset(preset) },
                                border = BorderStroke(
                                    width = if (selected) 2.dp else 1.dp,
                                    color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant,
                                ),
                                colors = CardDefaults.cardColors(
                                    containerColor = if (selected) {
                                        MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.5f)
                                    } else {
                                        MaterialTheme.colorScheme.surfaceContainerLow
                                    },
                                ),
                            ) {
                                Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
                                    Text(
                                        if (provider.supportsArchChoice) "${preset.title} · ${fb.architecture.label}" else preset.title,
                                        style = MaterialTheme.typography.labelLarge,
                                        fontWeight = FontWeight.SemiBold,
                                    )
                                    Text("${fb.vcpus} vCPU · ${fb.memoryGb} GB", style = MaterialTheme.typography.bodySmall)
                                    Text(
                                        "~${fb.currency.symbol}${fb.priceMonthly.toInt()}/mo",
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    )
                                }
                            }
                        }
                    }
                    ui.selectedSize?.let { sz ->
                        Text(
                            "Selected: ${sz.slug} — ${sz.displayLabel}",
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }

            if (showAllSizes) {
                item {
                    OutlinedTextField(
                        value = sizeFilter,
                        onValueChange = { sizeFilter = it },
                        modifier = Modifier.fillMaxWidth(),
                        singleLine = true,
                        placeholder = { Text("Filter by vCPU, GB, or slug (e.g. c-60, 256)") },
                    )
                }
                val filteredSizes = ui.availableSizes.filter { size ->
                    val q = sizeFilter.trim().lowercase()
                    q.isEmpty() ||
                        size.slug.lowercase().contains(q) ||
                        size.tier.lowercase().contains(q) ||
                        "${size.vcpus} vcpu".contains(q) ||
                        "${size.memoryGb} gb".contains(q)
                }
                items(filteredSizes, key = { it.slug }) { size ->
                    val active = ui.selectedSizeSlug == size.slug
                    Card(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable(enabled = !ui.isDeploying) {
                                controller.selectSize(size.slug)
                                showAllSizes = false
                            },
                        border = BorderStroke(
                            1.dp,
                            if (active) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant,
                        ),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 12.dp, vertical = 8.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(size.slug, fontWeight = FontWeight.SemiBold, style = MaterialTheme.typography.bodyMedium)
                                Text(size.displayLabel, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            Text(size.tier, style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                        }
                    }
                }
            }

            // Region selector
            item {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text("Region", style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.SemiBold)
                    FlowRow(
                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                        verticalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        ui.catalog.regions.forEach { region ->
                            FilterChip(
                                selected = ui.region == region.slug,
                                onClick = { if (!ui.isDeploying) controller.selectRegion(region.slug) },
                                label = { Text("${region.name} (${region.slug})") },
                            )
                        }
                    }
                }
            }

            // Collapsible Options
            item {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { showOptions = !showOptions }
                            .padding(vertical = 4.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text("Options (name, coding agents, domain)", style = MaterialTheme.typography.titleSmall)
                        Icon(
                            if (showOptions) Icons.Default.ExpandLess else Icons.Default.ExpandMore,
                            contentDescription = null,
                        )
                    }
                    if (showOptions) {
                        OutlinedTextField(
                            value = ui.serverName,
                            onValueChange = controller::updateServerName,
                            label = { Text("Server name") },
                            modifier = Modifier.fillMaxWidth(),
                            singleLine = true,
                            enabled = !ui.isDeploying,
                        )
                        OutlinedTextField(
                            value = ui.customDomain,
                            onValueChange = controller::updateCustomDomain,
                            label = { Text("Custom domain (optional)") },
                            placeholder = { Text("box.example.org") },
                            modifier = Modifier.fillMaxWidth(),
                            singleLine = true,
                            enabled = !ui.isDeploying,
                        )
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text("Add server's relay to Saved Relays", style = MaterialTheme.typography.bodyMedium)
                            Switch(
                                checked = ui.addRelayToPhone,
                                onCheckedChange = controller::toggleAddRelay,
                                enabled = !ui.isDeploying,
                            )
                        }
                        Text("Pre-install coding agents (in background)", style = MaterialTheme.typography.labelMedium)
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            CodingAgentChoice.entries.forEach { agent ->
                                FilterChip(
                                    selected = agent in ui.selectedAgents,
                                    onClick = { if (!ui.isDeploying) controller.toggleAgent(agent) },
                                    label = { Text(agent.label) },
                                )
                            }
                        }
                    }
                }
            }

            // Primary Deploy CTA
            item {
                Button(
                    onClick = { controller.deploy() },
                    modifier = Modifier.fillMaxWidth().height(50.dp),
                    enabled = !ui.isDeploying && ui.hasAccount,
                ) {
                    Icon(Icons.Default.Bolt, contentDescription = null)
                    Text(
                        if (ui.isDeploying) " Deploying…" else " Deploy Sheprd Server",
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.Bold,
                    )
                }
            }

            // Running droplets on this DigitalOcean account
            if (ui.catalog.droplets.isNotEmpty()) {
                item {
                    Text(
                        "Running Sheprd Servers",
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
                items(ui.catalog.droplets, key = { it.id }) { droplet ->
                    Card(
                        modifier = Modifier.fillMaxWidth(),
                        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(12.dp),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(droplet.name, fontWeight = FontWeight.SemiBold)
                                Text(
                                    "${droplet.sizeSlug} · ${droplet.vcpus} vCPU · ${droplet.memoryGb} GB · ${droplet.region}",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                droplet.ipv4?.let { ip ->
                                    Text(ip, style = MaterialTheme.typography.labelSmall, fontFamily = FontFamily.Monospace)
                                }
                            }
                            if (droplet.id in ui.destroyingIds) {
                                CircularProgressIndicator(modifier = Modifier.size(20.dp), strokeWidth = 2.dp)
                            } else {
                                IconButton(onClick = { confirmingDestroy = droplet }) {
                                    Icon(
                                        Icons.Default.Delete,
                                        contentDescription = "Destroy droplet",
                                        tint = MaterialTheme.colorScheme.error,
                                    )
                                }
                            }
                        }
                    }
                }
            }

            item { Spacer(Modifier.height(28.dp)) }
        }
    }

    confirmingDestroy?.let { droplet ->
        AlertDialog(
            onDismissRequest = { confirmingDestroy = null },
            title = { Text("Destroy ${droplet.name}?") },
            text = {
                Text("Permanently destroys ${droplet.sizeSlug} in ${droplet.region} on ${droplet.provider.displayName} and stops hourly billing immediately.")
            },
            confirmButton = {
                Button(
                    onClick = {
                        confirmingDestroy = null
                        controller.destroyDroplet(droplet)
                    },
                ) {
                    Text("Destroy")
                }
            },
            dismissButton = {
                TextButton(onClick = { confirmingDestroy = null }) {
                    Text("Cancel")
                }
            },
        )
    }
}
