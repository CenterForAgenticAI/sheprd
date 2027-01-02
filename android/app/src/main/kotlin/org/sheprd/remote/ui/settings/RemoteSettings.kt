package org.sheprd.remote.ui.settings

import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.ViewSidebar
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull
import org.sheprd.model.displayName
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.net.HostSettings
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.ui.design.*
import org.sheprd.remote.ui.navigation.PushStackHost
import org.sheprd.remote.ui.workspaces.ComputerSelectField
import org.sheprd.remote.ui.workspaces.toSelectOption

/** One editor per selected device. A late reply can only reach its original editor. */
internal class HostSettingsEditor {
    var snapshot by mutableStateOf<HostSettings?>(null)
        private set
    var pending by mutableStateOf<HostSettings.Edit?>(null)
        private set
    var busy by mutableStateOf(false)
        private set
    var problem by mutableStateOf<String?>(null)
        private set
    var conflict by mutableStateOf(false)
        private set
    var saved by mutableStateOf(false)
        private set
    private var generation = 0

    fun begin(edit: HostSettings.Edit?): Int? {
        if (busy || edit != null && (conflict || edit.revision != snapshot?.revision)) return null
        busy = true
        pending = edit
        problem = null
        saved = false
        conflict = false
        return ++generation
    }

    fun finish(ticket: Int, result: Result<HostSettings>) {
        if (generation != ticket) return
        busy = false
        result.onSuccess {
            snapshot = it
            saved = pending != null
            pending = null
        }.onFailure { error ->
            val status = (error as? RemoteStatusException)?.statusCode
            conflict = status == 409
            problem = when (status) {
                404 -> "Update Sheprd on this computer to edit its settings."
                409 -> "Settings changed on the computer. Reload and make your change again."
                else -> error.message ?: "Could not reach this computer."
            }
        }
    }

    fun subtitle() = when {
        busy -> if (pending == null) "Reading settings…" else "Saving changes…"
        saved -> "All changes saved"
        else -> snapshot?.let { "Connected · ${it.platform}" }
    }

    fun isCurrent(ticket: Int) = busy && generation == ticket

    fun disconnect() {
        generation++
        if (busy && pending != null) problem = "Disconnected before the save was confirmed. Reload to check."
        busy = false
        saved = false
    }
}

@Composable
internal fun RemoteSettingsEntry(name: String, onOpen: () -> Unit) {
    SettingsNavRow(
        icon = Icons.Rounded.Tune,
        tint = SettingsAccents.Computers,
        title = "Remote Settings",
        subtitle = "Edit Sheprd settings on $name",
        position = SettingsItemPosition.SINGLE,
        onClick = onOpen,
    )
}

private const val COMPUTER = "computer"
private const val INDEX = "settings"

@Composable
internal fun ComputerSettingsStack(
    fleet: FleetController,
    initialDevice: String,
    details: @Composable (open: () -> Unit) -> Unit,
) {
    var route by rememberSaveable(initialDevice) { mutableStateOf(COMPUTER) }
    var device by rememberSaveable(initialDevice) { mutableStateOf(initialDevice) }
    val editor = remember(device) { HostSettingsEditor() }
    val state by fleet.state.collectAsState()
    val machines = state.machines
    val selected = machines.find { it.computer.device == device }
    val online = selected?.status == MachineLinkState.ONLINE && !state.demoMode
    val scope = rememberCoroutineScope()
    val target = device
    fun request(edit: HostSettings.Edit?) {
        if (!online || target != device) return
        val ticket = editor.begin(edit) ?: return
        scope.launch {
            val result = runCatching {
                val (client, bearer) = fleet.sessionFor(target)
                // Obtaining a session can suspend through a disconnect.
                if (!editor.isCurrent(ticket)) return@launch
                check(fleet.state.value.machines.any {
                    it.computer.device == target && it.status == MachineLinkState.ONLINE &&
                        it.computer.fingerprint == client.fingerprint
                }) { "This computer is offline." }
                client.hostSettings(bearer, edit)
            }
            editor.finish(ticket, result)
            result.exceptionOrNull()?.let { if (it is CancellationException) throw it }
        }
    }
    val active = route != COMPUTER
    LaunchedEffect(editor, online, active) {
        if (!online) editor.disconnect()
        else if (active && editor.pending == null) request(null)
    }
    val stack = when (route) {
        COMPUTER -> listOf(COMPUTER)
        INDEX -> listOf(COMPUTER, INDEX)
        else -> listOf(COMPUTER, INDEX, route)
    }
    fun pop() { route = if (route == INDEX) COMPUTER else INDEX }
    PushStackHost(
        stack, ::pop, rememberSaveableStateHolder(), stateKey = { it },
        modifier = Modifier.fillMaxSize(), label = "computer_settings",
    ) { page ->
        if (page == COMPUTER) {
            details {
                device = initialDevice
                route = INDEX
            }
        } else {
            val computers = machines.map { it.computer }
            val options = machines.map { machine ->
                val option = machine.toSelectOption()
                val subtitle = if (option.id == device && online) editor.subtitle() ?: option.subtitle else option.subtitle
                option.copy(name = computers.displayName(machine.computer), subtitle = subtitle, enabled = option.online)
            }
            RemoteSettingsPage(page, editor, online, ::pop, { route = it }, ::request) {
                if (selected == null) {
                    SettingsFootnote("This computer is no longer paired.")
                } else {
                    ComputerSelectField(
                        options, device, onSelect = { device = it },
                        enabled = !editor.busy || editor.pending == null,
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun RemoteSettingsPage(
    page: String,
    editor: HostSettingsEditor,
    online: Boolean,
    back: () -> Unit,
    open: (String) -> Unit,
    request: (HostSettings.Edit?) -> Unit,
    selector: @Composable () -> Unit,
) {
    var query by rememberSaveable { mutableStateOf("") }
    var choosing by remember(editor) { mutableStateOf<String?>(null) }
    val snapshot = editor.snapshot
    val enabled = online && !editor.busy && editor.problem == null
    fun save(field: HostSettings.Field, value: JsonPrimitive) {
        if (enabled && snapshot != null && field.value != value) {
            request(HostSettings.Edit(field.key, value, snapshot.revision))
        }
    }
    Column(Modifier.fillMaxSize()) {
        TopAppBar(
            title = { Text(if (page == INDEX) "Remote Settings" else page) },
            navigationIcon = {
                IconButton(onClick = back) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") }
            },
            actions = {
                IconButton(onClick = { request(null) }, enabled = online && !editor.busy && editor.pending == null) {
                    Icon(Icons.Rounded.Refresh, "Reload")
                }
            },
        )
        Column(Modifier.padding(horizontal = Tokens.Space.xl)) content@{
            selector()
            if (editor.busy) LinearProgressIndicator(Modifier.fillMaxWidth())
            editor.problem?.let { problem ->
                val edit = editor.pending
                SettingsBannerCard(
                    Icons.Rounded.ErrorOutline, SettingsAccents.Warning,
                    when {
                        edit == null -> "Cannot read settings"
                        editor.conflict -> "Change not saved"
                        else -> "Change not confirmed"
                    },
                    problem,
                    modifier = Modifier.padding(top = Tokens.Space.l),
                    actionLabel = if (online) "Reload" else null,
                    onAction = { request(null) },
                    secondaryActionLabel = if (edit != null && online && !editor.conflict) "Retry save" else null,
                    onSecondaryAction = { request(edit) },
                )
            }
            if (snapshot == null) {
                if (!online) SettingsFootnote("Connect to this computer to read its settings.")
                return@content
            }
            val fields = snapshot.fields
            if (page == INDEX) {
                OutlinedTextField(
                    value = query, onValueChange = { query = it }, singleLine = true,
                    placeholder = { Text("Search settings") },
                    leadingIcon = { Icon(Icons.Rounded.Search, null) },
                    modifier = Modifier.fillMaxWidth().padding(top = Tokens.Space.l),
                )
            }
            val showingIndex = page == INDEX && query.isBlank()
            val visible = if (page == INDEX) fields.filter { it.matches(query) } else fields.filter { it.page == page }
            key(showingIndex) {
                LazyColumn(contentPadding = PaddingValues(vertical = Tokens.Space.l)) {
                    if (showingIndex) {
                        val pages = fields.groupBy { it.page }
                        pages.keys.groupBy { category(it).first }.forEach { (heading, names) ->
                            item {
                                SettingsSectionHeader(heading)
                                SettingsExpressiveGroup {
                                    names.forEachIndexed { i, name ->
                                        val (_, icon, color) = category(name)
                                        SettingsNavRow(
                                            icon, color, name,
                                            pages.getValue(name).map { it.group }.distinct().joinToString(" · "),
                                            settingsPositionFor(i, names.size), onClick = { open(name) },
                                        )
                                    }
                                }
                            }
                        }
                    } else {
                        if (visible.isEmpty()) item { SettingsFootnote("No matching settings") }
                        visible.groupBy { if (page == INDEX) "${it.page} · ${it.group}" else it.group }.forEach { (group, rows) ->
                            item {
                                SettingsSectionHeader(group)
                                SettingsExpressiveGroup {
                                    rows.forEachIndexed { i, field ->
                                        val (_, icon, color) = category(field.page)
                                        val value = editor.pending?.takeIf { it.key == field.key }?.value ?: field.value
                                        val position = settingsPositionFor(i, rows.size)
                                        val checked = value?.booleanOrNull
                                        if (checked != null) {
                                            SettingsSwitchRow(
                                                icon, color, field.title, checked = checked, position = position,
                                                subtitle = if (field.key == "chat.auto_rename_spaces") {
                                                    "Sends chat excerpts to the same agent for naming."
                                                } else null,
                                                enabled = enabled, onCheckedChange = { save(field, JsonPrimitive(it)) },
                                            )
                                        } else {
                                            SettingsNavRow(
                                                icon, color, field.title, field.label(value), position,
                                                onClick = { choosing = field.key }, enabled = enabled,
                                            )
                                        }
                                    }
                                }
                                if (rows.any { it.key == "chat.sleep_after" }) {
                                    SettingsFootnote("Freezes idle Claude and Codex agents on Linux to free memory. Reopen a chat to resume.")
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    val chosen = snapshot?.fields?.find { it.key == choosing }
    if (chosen != null && enabled) {
        ModalBottomSheet(onDismissRequest = { choosing = null }) {
            SettingsSectionHeader(chosen.title)
            LazyColumn(contentPadding = PaddingValues(horizontal = Tokens.Space.xl),
                verticalArrangement = Arrangement.spacedBy(Tokens.Space.xxs)) {
                itemsIndexed(chosen.options) { i, option ->
                    SettingsChoiceRow(
                        option.title, selected = option.value == chosen.value,
                        position = settingsPositionFor(i, chosen.options.size),
                        onClick = {
                            choosing = null
                            save(chosen, option.value)
                        },
                    )
                }
            }
        }
    }
}

private fun category(name: String): Triple<String, ImageVector, Color> = when (name) {
    "General" -> Triple("Desktop", Icons.Rounded.Settings, SettingsAccents.Computers)
    "Chat" -> Triple("Desktop", Icons.Rounded.ChatBubbleOutline, SettingsAccents.Chats)
    "Notifications" -> Triple("Desktop", Icons.Rounded.Notifications, SettingsAccents.Notifications)
    "Sound" -> Triple("Desktop", Icons.AutoMirrored.Rounded.VolumeUp, SettingsAccents.Sounds)
    "Theme" -> Triple("Appearance", Icons.Rounded.Palette, SettingsAccents.Font)
    "Fonts" -> Triple("Appearance", Icons.Rounded.FormatSize, SettingsAccents.Font)
    "Sidebar" -> Triple("Appearance", Icons.AutoMirrored.Rounded.ViewSidebar, SettingsAccents.Computers)
    "Tabs & Panes" -> Triple("Appearance", Icons.Rounded.Tab, SettingsAccents.Fleet)
    "Status Bar" -> Triple("Appearance", Icons.Rounded.SpaceDashboard, SettingsAccents.Relays)
    "Indicators" -> Triple("Appearance", Icons.Rounded.Adjust, SettingsAccents.Sounds)
    else -> Triple("Advanced", Icons.Rounded.Science, SettingsAccents.Fleet)
}
