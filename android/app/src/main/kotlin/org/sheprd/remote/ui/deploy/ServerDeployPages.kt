package org.sheprd.remote.ui.deploy

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.SearchOff
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import org.sheprd.deploy.CodingAgentChoice
import org.sheprd.deploy.DropletSize
import org.sheprd.deploy.DropletSizing
import org.sheprd.remote.deploy.ServerDeployUiState
import org.sheprd.remote.ui.design.AgentIcon
import org.sheprd.remote.ui.design.ButtonRole
import org.sheprd.remote.ui.design.EmptyState
import org.sheprd.remote.ui.design.FilledField
import org.sheprd.remote.ui.design.SearchField
import org.sheprd.remote.ui.design.SectionHeader
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsChoiceRow
import org.sheprd.remote.ui.design.SettingsFootnote
import org.sheprd.remote.ui.design.SheprdButton
import org.sheprd.remote.ui.design.Tokens
import org.sheprd.remote.ui.design.settingsPositionFor

private val listPadding = PaddingValues(start = Tokens.Space.xl, end = Tokens.Space.xl, bottom = Tokens.Space.xxxl)

/** The named presets, then every other size the region offers by tier, or what a search finds. */
@Composable
internal fun SizePage(ui: ServerDeployUiState, onSelect: (String) -> Unit) {
    var query by remember { mutableStateOf("") }
    val found = remember(ui.catalog.sizes, ui.region, query) { DropletSizing.search(ui.availableSizes, query) }
    SearchField(
        query,
        { query = it },
        "vCPU, GB, or name",
        Modifier.padding(horizontal = Tokens.Space.xl).padding(bottom = Tokens.Space.xs),
    )
    if (found.isEmpty()) {
        EmptyState(Icons.Rounded.SearchOff, "No such size", "Try an amount, such as 16 vCPU or 64 GB.")
        return
    }
    LazyColumn(Modifier.fillMaxSize(), contentPadding = listPadding, verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
        val (presets, others) = found.partition { it.preset != null }
        sizeSection("Suggested", presets, ui, onSelect)
        others.groupBy { it.tier }.forEach { (tier, sizes) -> sizeSection(tier, sizes, ui, onSelect) }
    }
}

private fun LazyListScope.sizeSection(title: String, sizes: List<DropletSize>, ui: ServerDeployUiState, onSelect: (String) -> Unit) {
    if (sizes.isEmpty()) return
    item(key = "section-$title") { SectionHeader(title, count = sizes.size) }
    itemsIndexed(sizes, key = { _, size -> size.slug }) { index, size ->
        SettingsChoiceRow(
            title = "${size.preset?.title ?: size.slug} · ${ui.price(size)}",
            subtitle = size.specs,
            selected = ui.selectedSizeSlug == size.slug,
            position = settingsPositionFor(index, sizes.size),
            onClick = { onSelect(size.slug) },
        )
    }
}

@Composable
internal fun RegionPage(ui: ServerDeployUiState, onSelect: (String) -> Unit) {
    val regions = ui.catalog.regions
    LazyColumn(Modifier.fillMaxSize(), contentPadding = listPadding, verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
        itemsIndexed(regions, key = { _, region -> region.slug }) { index, region ->
            SettingsChoiceRow(
                title = region.name,
                subtitle = region.slug,
                selected = ui.region == region.slug,
                position = settingsPositionFor(index, regions.size),
                onClick = { onSelect(region.slug) },
            )
        }
    }
}

@Composable
internal fun DetailsPage(ui: ServerDeployUiState, actions: ServerDeployActions) {
    FieldPage {
        LabeledField("Server name", ui.serverName, actions::updateServerName, "sheprd-server")
        LabeledField("Custom domain", ui.customDomain, actions::updateCustomDomain, "box.example.org", KeyboardType.Uri)
        SettingsFootnote("Optional. Without a domain, the server gets an address of its own.")
    }
}

@Composable
internal fun AgentsPage(ui: ServerDeployUiState, actions: ServerDeployActions) {
    val agents = CodingAgentChoice.entries
    LazyColumn(Modifier.fillMaxSize(), contentPadding = listPadding, verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
        itemsIndexed(agents, key = { _, agent -> agent.key }) { index, agent ->
            SettingsCardItem(settingsPositionFor(index, agents.size), onClick = { actions.toggleAgent(agent) }) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(horizontal = Tokens.Space.xl, vertical = Tokens.Space.m),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l),
                ) {
                    AgentIcon(agent.key)
                    Text(agent.label, style = MaterialTheme.typography.bodyLarge, fontWeight = FontWeight.Medium, modifier = Modifier.weight(1f))
                    Switch(
                        checked = agent in ui.selectedAgents,
                        onCheckedChange = { actions.toggleAgent(agent) },
                        modifier = Modifier.semantics { contentDescription = agent.label },
                    )
                }
            }
        }
        item(key = "note") { SettingsFootnote("Installed in the background once the server is up.") }
    }
}

@Composable
internal fun TokenPage(ui: ServerDeployUiState, actions: ServerDeployActions) {
    FieldPage {
        ui.errorMessage?.let { DeployError(it) }
        LabeledField("DigitalOcean API token", ui.token, actions::updateToken, "dop_v1_…", KeyboardType.Password, secret = true)
        SettingsFootnote("Saved encrypted on this phone.")
        SheprdButton(
            if (ui.loadingCatalog) "Checking the token…" else "Save token",
            onClick = actions::saveToken,
            modifier = Modifier.fillMaxWidth().padding(top = Tokens.Space.l),
            enabled = !ui.loadingCatalog && ui.token.isNotBlank(),
        )
        SheprdButton("Get a token from DigitalOcean", onClick = actions::openTokensPage, modifier = Modifier.fillMaxWidth(), role = ButtonRole.QUIET)
    }
}

@Composable
private fun FieldPage(content: @Composable () -> Unit) {
    Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(listPadding)) { content() }
}

@Composable
private fun LabeledField(
    label: String,
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    keyboard: KeyboardType = KeyboardType.Text,
    secret: Boolean = false,
) {
    SectionHeader(label)
    FilledField(
        value = value,
        onValueChange = onValueChange,
        placeholder = placeholder,
        modifier = Modifier.fillMaxWidth().semantics { contentDescription = label },
        singleLine = true,
        visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = keyboard),
    )
}
