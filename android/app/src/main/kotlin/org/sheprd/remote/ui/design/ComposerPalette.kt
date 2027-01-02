package org.sheprd.remote.ui.design

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.offset
import kotlinx.coroutines.launch
import org.sheprd.model.ComposerChoice
import org.sheprd.model.ComposerChoice.Tab
import org.sheprd.model.DraftContext.Kind
import org.sheprd.model.NextSuggestion

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun ComposerPalette(
    agent: String,
    choices: List<ComposerChoice>,
    tab: Tab,
    busy: Boolean,
    full: Boolean,
    onTab: (Tab) -> Unit,
    onDismiss: () -> Unit,
    onPick: (ComposerChoice) -> Unit,
    onPhotos: () -> Unit,
    onCamera: (() -> Unit)?,
    onPaste: (() -> Unit)?,
    onContext: ((Kind) -> Unit)?,
    onManage: () -> Unit,
    /** Offers Suggestions, which only a chat has. */
    suggests: Boolean = false,
    /** Offers a time limit, which only some chats keep. */
    onTimer: (() -> Unit)? = null,
    sendsImmediately: (ComposerChoice) -> Boolean = { false },
) {
    // The tab is remembered across composers, one of which has no Suggestions.
    val shown = if (tab == Tab.Suggestions && !suggests) Tab.Commands else tab
    val tabs = Tab.entries.filter { suggests || it != Tab.Suggestions }
    val sheet = rememberModalBottomSheetState()
    val scope = rememberCoroutineScope()
    var query by remember(shown) { mutableStateOf("") }
    var searching by remember { mutableStateOf(false) }
    val rows = remember(choices, shown, query) { choices.filter { it.tab == shown && it.matches(query, inline = false) } }
    fun choose(action: () -> Unit) {
        onDismiss()
        action()
    }
    ModalBottomSheet(onDismissRequest = onDismiss, sheetState = sheet) {
        LazyColumn(
            Modifier.fillMaxWidth().fillMaxHeight(0.94f).imePadding(),
            contentPadding = PaddingValues(horizontal = Tokens.Space.xl),
        ) {
            if (!searching) item {
                Row(Modifier.fillMaxWidth().padding(bottom = Tokens.Space.xl), horizontalArrangement = Arrangement.SpaceEvenly) {
                    QuickAction("Photos", Icons.Outlined.PhotoLibrary, !full) { choose(onPhotos) }
                    if (onCamera != null) QuickAction("Camera", Icons.Outlined.PhotoCamera, !full) { choose(onCamera) }
                    if (onContext != null) {
                        QuickAction("Files", Icons.Outlined.Folder) { choose { onContext(Kind.FILE) } }
                        Box {
                            var open by remember { mutableStateOf(false) }
                            QuickAction("Context", Icons.Outlined.Layers) { open = true }
                            DropdownMenu(expanded = open, onDismissRequest = { open = false }) {
                                Kind.entries.filter { it != Kind.FILE }.forEach { kind ->
                                    DropdownMenuItem(text = { Text(kind.title) }, onClick = { choose { onContext(kind) } })
                                }
                            }
                        }
                    }
                    if (onTimer != null) QuickAction("Timer", Icons.Outlined.Timer) { choose(onTimer) }
                }
                if (onPaste != null) TextButton(onClick = { choose(onPaste) }, enabled = !full) { Text("Paste Photo") }
            }
            item(key = "tabs") {
                SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
                    tabs.forEachIndexed { index, page ->
                        SegmentedButton(
                            selected = shown == page,
                            onClick = { onTab(page) },
                            shape = SegmentedButtonDefaults.itemShape(index, tabs.size),
                            icon = {},
                            label = {
                                Text(page.name, Modifier.intoPadding(), maxLines = 1, overflow = TextOverflow.Ellipsis,
                                    style = MaterialTheme.typography.labelMedium)
                            },
                        )
                    }
                }
            }
            item(key = "search") {
                SearchField(query, { query = it }, "Search " + shown.name.lowercase(),
                    Modifier.padding(vertical = Tokens.Space.m).onFocusChanged {
                        searching = it.hasFocus
                        if (searching) scope.launch { sheet.expand() }
                    })
            }
            if (shown != Tab.Suggestions || rows.isEmpty()) item {
                Row(Modifier.fillMaxWidth().heightIn(min = Tokens.Size.tapTargetAndroid), verticalAlignment = Alignment.CenterVertically) {
                    Heading(when (shown) {
                        Tab.Commands -> agent
                        Tab.Shortcuts -> "Text shortcuts"
                        Tab.Skills -> "Available to $agent"
                        Tab.Suggestions -> "Suggested in this chat"
                    }, Modifier.weight(1f))
                    if (shown == Tab.Shortcuts) TextButton(onClick = { choose(onManage) }) { Text("Manage") }
                }
                if (rows.isEmpty()) Text(when {
                    query.isNotBlank() -> "No results"
                    shown == Tab.Suggestions -> "No suggestions in this chat yet"
                    else -> "No " + shown.name.lowercase() + " available"
                })
            }
            fun list(rows: List<ComposerChoice>) = items(rows) { row ->
                PaletteRow(row, busy, sendsImmediately(row)) { choose { onPick(row) } }
                HorizontalDivider()
            }
            if (shown == Tab.Suggestions) {
                val (now, earlier) = rows.partition { it.current }
                for ((name, group) in listOf("Suggested now" to now, "Earlier in this chat" to earlier)) {
                    if (group.isEmpty()) continue
                    item(key = name) { Heading(name, Modifier.padding(vertical = Tokens.Space.m)) }
                    list(group)
                }
            } else {
                list(rows)
            }
        }
    }
}

@Composable
private fun Heading(text: String, modifier: Modifier = Modifier) =
    Text(text, modifier.semantics { heading() }, style = MaterialTheme.typography.titleSmall)

/** Lets a segment's label use most of the button's own padding, so four fit a narrow phone on one line. */
private fun Modifier.intoPadding() = layout { measurable, constraints ->
    val room = (Tokens.Space.m * 2).roundToPx()
    val label = measurable.measure(constraints.copy(minWidth = 0).offset(horizontal = room))
    val width = label.width.coerceAtMost(constraints.maxWidth)
    layout(width, label.height) { label.place((width - label.width) / 2, 0) }
}

@Composable
private fun QuickAction(label: String, icon: ImageVector, enabled: Boolean = true, action: () -> Unit) {
    Column(Modifier.clickable(enabled = enabled, onClick = action), horizontalAlignment = Alignment.CenterHorizontally) {
        Surface(shape = androidx.compose.foundation.shape.CircleShape, color = MaterialTheme.colorScheme.surfaceContainerHighest) {
            Icon(icon, null, Modifier.padding(Tokens.Space.xl), tint = if (enabled) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.outline)
        }
        Text(label, style = MaterialTheme.typography.labelLarge)
    }
}

@Composable
private fun PaletteRow(row: ComposerChoice, busy: Boolean, sends: Boolean = false, onClick: () -> Unit) {
    val waiting = busy && row.tab == Tab.Commands && !row.opensSession
    val icon = when (row.tab) {
        Tab.Suggestions -> Icons.Outlined.Lightbulb
        Tab.Skills -> Icons.Outlined.Extension
        Tab.Shortcuts -> if (row.shortcut?.pinned == true) Icons.Outlined.PushPin else Icons.Outlined.Bolt
        Tab.Commands -> when (row.title) {
            "/review" -> Icons.Outlined.Search
            "/compact" -> Icons.Outlined.Compress
            "/model" -> Icons.Outlined.ViewInAr
            "/status" -> Icons.Outlined.BarChart
            else -> Icons.Outlined.Terminal
        }
    }
    Row(Modifier.fillMaxWidth().heightIn(min = Tokens.Size.tapTargetAndroid).clickable(onClick = onClick)
        .padding(vertical = Tokens.Space.m), verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Tokens.Space.l)) {
        Icon(icon, null, tint = MaterialTheme.colorScheme.primary)
        Column(Modifier.weight(1f)) {
            Text(row.title, fontWeight = FontWeight.SemiBold, fontFamily = if (row.tab == Tab.Commands) FontFamily.Monospace else null)
            if (waiting || row.detail.isNotBlank()) Text(
                if (waiting) row.queuedDetail else row.detail, maxLines = 2,
                overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (sends && row.runs) Icon(Icons.Outlined.Terminal, "Run immediately")
        else if (sends) Icon(Icons.Outlined.ArrowUpward, "Send immediately")
        else Icon(if (row.opensSession) Icons.Outlined.ChevronRight else Icons.Outlined.NorthWest, null)
    }
}

@Composable
internal fun SlashResults(choices: List<ComposerChoice>, query: String, busy: Boolean, browse: (Tab) -> Unit, pick: (ComposerChoice) -> Unit) {
    val matches = remember(choices, query) { choices.filter { it.matches(query, inline = true) }.groupBy { it.tab } }
    if (matches.isEmpty()) return
    Surface(Modifier.padding(horizontal = Tokens.Space.l), shape = MaterialTheme.shapes.large, tonalElevation = Tokens.Space.xs) {
        LazyColumn(Modifier.heightIn(max = 240.dp).padding(horizontal = Tokens.Space.l)) {
            for (tab in Tab.entries) {
                val rows = matches[tab] ?: continue
                item {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(tab.name, Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
                        TextButton(onClick = { browse(tab) }) { Text("See All") }
                    }
                }
                items(rows.take(2)) { row -> PaletteRow(row, busy) { pick(row) } }
            }
        }
    }
}

private val suggestedSamples = listOf(
    "Merge PR #12 `$ gh pr merge 12 --merge`" to true,
    "Apply the fix to iOS too" to true,
    "Run the full test suite" to false,
).map { (text, current) ->
    val step = NextSuggestion.plain(text)
    ComposerChoice(Tab.Suggestions, step.label, step.run.orEmpty(), step.text, suggestion = step, current = current, runs = step.run != null)
}

@Composable
internal fun ComposerPaletteSample() {
    var paletteDraft by remember { mutableStateOf<String?>(null) }
    var tab by remember { mutableStateOf(Tab.Shortcuts) }
    Text("Preview the send and insert arrows. Nothing is sent.", style = MaterialTheme.typography.bodySmall)
    TextButton(onClick = { tab = Tab.Shortcuts; paletteDraft = "" }) { Text("Shortcuts in an empty composer") }
    TextButton(onClick = { tab = Tab.Shortcuts; paletteDraft = "Check the tests first." }) { Text("Shortcuts with a draft") }
    TextButton(onClick = { tab = Tab.Suggestions; paletteDraft = "" }) { Text("Suggestions, current and earlier") }
    val draft = paletteDraft ?: return
    ComposerPalette(
        "Codex", suggestedSamples + ComposerChoice.choices(listOf(org.sheprd.model.SlashCommand("skill:pdf", "Read PDFs")),
            listOf(org.sheprd.model.TextShortcut("a", "Commit", "Commit the changes")), true, true),
        tab, false, false, { tab = it }, { paletteDraft = null }, {}, {}, {}, {}, {}, {},
        suggests = true, onTimer = {},
        sendsImmediately = { it.sendsImmediately(draft, hasAttachments = false, canSend = true, offered = suggestedSamples.mapNotNull { row -> row.suggestion }) },
    )
}
