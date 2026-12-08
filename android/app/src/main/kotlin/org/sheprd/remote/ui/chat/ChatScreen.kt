package org.sheprd.remote.ui.chat

import android.net.Uri
import android.os.Build
import android.view.HapticFeedbackConstants
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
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
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.AttachFile
import androidx.compose.material.icons.filled.Build
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ExpandLess
import androidx.compose.material.icons.filled.ExpandMore
import androidx.compose.material.icons.filled.FilterList
import androidx.compose.material.icons.filled.Folder
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Replay
import androidx.compose.material.icons.filled.Schedule
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.StarOutline
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material.icons.filled.Terminal
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.CloudOff
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.sheprd.model.AgentActivityKind
import org.sheprd.model.AgentInteraction
import org.sheprd.model.AgentMessage
import org.sheprd.model.BubbleEffect
import org.sheprd.model.ChatCommand
import org.sheprd.model.ChatItem
import org.sheprd.model.ChatTurns
import org.sheprd.model.EntryKind
import org.sheprd.model.Home
import org.sheprd.model.MarkdownBlock
import org.sheprd.model.NextStep
import org.sheprd.model.OptionCategory
import org.sheprd.model.OptionKind
import org.sheprd.model.PaneKey
import org.sheprd.model.PlanStatus
import org.sheprd.model.ScreenEffect
import org.sheprd.model.SharedFileLink
import org.sheprd.model.TerminalItem
import org.sheprd.model.Tool
import org.sheprd.model.ToolContent
import org.sheprd.model.ToolStatus
import org.sheprd.model.Transcript
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.ui.components.AnswerCard
import org.sheprd.remote.ui.components.ContextRing
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.components.JumpToLatestFab
import org.sheprd.remote.ui.components.WorkingOrbit
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.theme.SheprdColors

@Immutable
private sealed class ChatListItem {
    abstract val key: String
    abstract val contentType: String

    data class Prompt(val turnId: Long, val text: String) : ChatListItem() {
        override val key: String = "p:$turnId"
        override val contentType: String = "prompt"
    }

    data class Tools(val turnId: Long, val tools: List<Tool>) : ChatListItem() {
        override val key: String = "t:$turnId"
        override val contentType: String = "tools"
    }

    data class MarkdownRow(val id: String, val block: MarkdownBlock) : ChatListItem() {
        override val key: String = id
        override val contentType: String = when (block) {
            is MarkdownBlock.Paragraph -> "md_p"
            is MarkdownBlock.Heading -> "md_h"
            is MarkdownBlock.Code -> "md_code"
            is MarkdownBlock.BulletList -> "md_list"
            is MarkdownBlock.Quote -> "md_quote"
            is MarkdownBlock.Table -> "md_table"
            MarkdownBlock.Rule -> "md_rule"
        }
    }

    data class BubbleRow(val id: String, val effect: BubbleEffect, val blocks: List<MarkdownBlock>) : ChatListItem() {
        override val key: String = id
        override val contentType: String = "bubble"
    }

    data class InteractionRow(val id: String, val interaction: AgentInteraction) : ChatListItem() {
        override val key: String = id
        override val contentType: String = "interaction"
    }

    data class ReplayEffectRow(val id: String, val effect: ScreenEffect) : ChatListItem() {
        override val key: String = id
        override val contentType: String = "replay"
    }

    data class NoticeRow(val id: String, val text: String) : ChatListItem() {
        override val key: String = id
        override val contentType: String = "notice"
    }

    data class TurnFooter(val turnId: Long, val text: String) : ChatListItem() {
        override val key: String = "f:$turnId"
        override val contentType: String = "footer"
    }
}

private fun flattenChatTurns(entries: List<org.sheprd.model.Entry>, promptsOnly: Boolean): List<ChatListItem> {
    val turns = ChatTurns.split(entries)
    if (turns.isEmpty()) return emptyList()
    return buildList(turns.size * 4) {
        for (turn in turns) {
            turn.prompt?.let { p ->
                val userText = (p.kind as? EntryKind.User)?.text.orEmpty()
                add(ChatListItem.Prompt(turn.id, userText))
            }
            if (promptsOnly) continue
            val tools = turn.tools
            if (tools.isNotEmpty()) {
                add(ChatListItem.Tools(turn.id, tools))
            }
            for ((entryIdx, entry) in turn.entries.withIndex()) {
                when (val kind = entry.kind) {
                    is EntryKind.Agent -> {
                        val parsed = cachedAgentMessage(kind.text)
                        for ((partIdx, part) in parsed.parts.withIndex()) {
                            when (part) {
                                is AgentMessage.Part.Markdown -> {
                                    for ((blockIdx, block) in part.blocks.withIndex()) {
                                        add(ChatListItem.MarkdownRow("b:${turn.id}:$entryIdx:$partIdx:$blockIdx", block))
                                    }
                                }
                                is AgentMessage.Part.Bubble -> {
                                    add(ChatListItem.BubbleRow("bb:${turn.id}:$entryIdx:$partIdx", part.effect, part.blocks))
                                }
                                is AgentMessage.Part.Interaction -> {
                                    add(ChatListItem.InteractionRow("ix:${turn.id}:$entryIdx:$partIdx", part.interaction))
                                }
                                is AgentMessage.Part.Cue -> {}
                            }
                        }
                        parsed.screen?.let { effect ->
                            add(ChatListItem.ReplayEffectRow("fx:${turn.id}:$entryIdx", effect))
                        }
                    }
                    is EntryKind.NoticeEntry -> {
                        add(ChatListItem.NoticeRow("n:${turn.id}:$entryIdx", kind.text))
                    }
                    else -> {}
                }
            }
            turn.summary?.let { sum ->
                val duration = formatTurnDuration(sum.durationMs)
                val tok = sum.tokens?.let { " · ${formatCompactCount(it.total)} tokens" }.orEmpty()
                add(ChatListItem.TurnFooter(turn.id, "$duration$tok · ${sum.end.wire}"))
            }
        }
    }
}

private data class ChatScreenMeta(
    val item: ChatItem? = null,
    val terminal: TerminalItem? = null,
    val workspace: Home.Workspace? = null,
    val activeMachine: Home.Machine? = null,
    val title: String = "",
)

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ChatScreen(
    fleet: FleetController,
    key: PaneKey,
    fallbackTitle: String,
    activity: FragmentActivity?,
    showBack: Boolean = true,
    onBack: () -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
) {
    // Scope observation strictly to this chat's metadata so unrelated workspace updates across
    // the fleet never recompose an open conversation.
    val metaFlow = remember(key, fallbackTitle) {
        fleet.state.map { st ->
            val foundItem = st.chatItems.firstOrNull { it.key == key }
            val foundTerm = st.terminalItems.firstOrNull { it.computer.device == key.device && it.agent?.pane == key.pane }
            val ws = foundItem?.workspace ?: foundTerm?.workspace
            val machine = st.machines
                .firstOrNull { it.computer.device == key.device }
                ?.home
                ?.machineFor(key.pane, ws?.id)
            val resolvedTitle = foundItem?.chat?.title?.takeIf { it.isNotBlank() } ?: foundTerm?.title ?: fallbackTitle
            ChatScreenMeta(foundItem, foundTerm, ws, machine, resolvedTitle)
        }.distinctUntilChanged()
    }
    val meta by metaFlow.collectAsState(initial = ChatScreenMeta(title = fallbackTitle))
    val settings by fleet.settings.collectAsState()
    val chatFlow = remember(key) { fleet.observeChat(key) }
    val chatState by chatFlow.collectAsState()
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val listState = rememberLazyListState()

    DisposableEffect(key) {
        onDispose { fleet.closeChat(key) }
    }

    val item = meta.item
    val terminal = meta.terminal
    val workspace = meta.workspace
    val activeMachine = meta.activeMachine
    val title = meta.title
    val favoriteKey = item?.key ?: terminal?.let { t -> t.agent?.pane?.let { PaneKey(t.computer.device, it) } }
    val isFavorite = item?.favorite ?: terminal?.favorite ?: false
    val transcript = chatState.transcript

    var promptsOnly by remember { mutableStateOf(false) }
    var hideSessionRibbon by remember { mutableStateOf(false) }
    var showSessionSheet by remember { mutableStateOf(false) }
    var showActivityPanel by remember { mutableStateOf(false) }
    var showLiveMachine by remember { mutableStateOf(false) }
    var expandLiveMachine by remember { mutableStateOf(false) }
    val liveMachineState = remember(key) { LiveMachineViewerState() }
    LaunchedEffect(key.device, activeMachine?.name, activeMachine?.hostId) {
        liveMachineState.syncTarget(key.device, activeMachine)
    }
    var activeScreenEffect by remember { mutableStateOf<ScreenEffect?>(null) }
    var activeSharedFile by remember { mutableStateOf<SharedFileLink?>(null) }
    var draft by remember { mutableStateOf("") }
    var pickedImages by remember { mutableStateOf<List<Uri>>(emptyList()) }
    var sending by remember { mutableStateOf(false) }
    var sendError by remember { mutableStateOf<String?>(null) }
    val composerFocus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val view = LocalView.current
    val ribbonThresholdPx = with(LocalDensity.current) { 28.dp.toPx() }
    val ribbonScrollConnection = remember(ribbonThresholdPx) {
        object : NestedScrollConnection {
            private var accumulated = 0f

            override fun onPostScroll(consumed: Offset, available: Offset, source: NestedScrollSource): Offset {
                if (source != NestedScrollSource.UserInput || consumed.y == 0f) return Offset.Zero
                // Dragging downward (consumed.y > 0) scrolls up toward earlier messages.
                accumulated = if ((accumulated > 0f && consumed.y < 0f) || (accumulated < 0f && consumed.y > 0f)) {
                    consumed.y
                } else {
                    accumulated + consumed.y
                }
                if (accumulated >= ribbonThresholdPx) {
                    hideSessionRibbon = true
                    accumulated = 0f
                } else if (accumulated <= -ribbonThresholdPx) {
                    hideSessionRibbon = false
                    accumulated = 0f
                }
                return Offset.Zero
            }
        }
    }

    LaunchedEffect(listState.canScrollForward, promptsOnly) {
        if (!listState.canScrollForward || promptsOnly) hideSessionRibbon = false
    }

    fun toggleFavorite() {
        val target = favoriteKey ?: return
        if (settings.haptics) view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
        fleet.setFavorite(target, !isFavorite)
    }

    // Sends the composer's text and pictures, or types the text into a read-only chat's terminal.
    fun submit(text: String, uris: List<Uri>, onSent: () -> Unit) {
        sending = true
        sendError = null
        scope.launch {
            val err = if (transcript?.readOnly == true) {
                fleet.sendTermPaste(key, text)
                fleet.sendTermKeys(key, listOf("Enter"))
                null
            } else {
                val imgs = uris.mapNotNull { u ->
                    runCatching { context.contentResolver.openInputStream(u)?.use { it.readBytes() } }.getOrNull()
                }
                fleet.uploadAndPrompt(key, text, imgs)
            }
            if (err == null) {
                onSent()
            } else {
                sendError = err
            }
            sending = false
        }
    }

    val dismissedNext = NextStepDismissals.of(key)
    val composerEmpty = draft.isBlank() && pickedImages.isEmpty()
    val nextStep = remember(transcript, composerEmpty, dismissedNext) {
        NextStep.shown(transcript, composerEmpty = composerEmpty, dismissedEntry = dismissedNext)
    }

    val photoPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.PickMultipleVisualMedia(maxItems = 4),
    ) { uris -> if (uris.isNotEmpty()) pickedImages = uris }

    // Split turns and parse Markdown blocks off the UI thread so streaming multi-MB transcripts
    // never block frames, and flatten into per-block LazyColumn items for silky 120Hz scrolling.
    val flatItems by produceState<List<ChatListItem>>(initialValue = emptyList(), transcript?.entries, promptsOnly) {
        val entries = transcript?.entries.orEmpty()
        value = if (entries.isEmpty()) {
            emptyList()
        } else {
            withContext(Dispatchers.Default) { flattenChatTurns(entries, promptsOnly) }
        }
    }
    var jumpedInitially by remember(key) { mutableStateOf(false) }

    LaunchedEffect(flatItems.size) {
        if (flatItems.isNotEmpty()) {
            val target = (listState.layoutInfo.totalItemsCount - 1).coerceAtLeast(flatItems.lastIndex)
            if (!jumpedInitially) {
                jumpedInitially = true
                listState.scrollToItem(target)
            } else {
                val lastVisible = listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
                if (target - lastVisible <= 4) {
                    listState.animateScrollToItem(target)
                }
            }
        }
    }

    Box(modifier = Modifier.fillMaxSize()) {
        Column(modifier = Modifier.fillMaxSize().imePadding()) {
            TopAppBar(
                title = {
                    Column {
                        Text(title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
                        if (workspace != null) {
                            Text(
                                workspace.label,
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.primary,
                                maxLines = 1,
                                modifier = Modifier.clickable { onOpenWorkspace(WorkspaceKey(key.device, workspace.id)) },
                            )
                        }
                    }
                },
                navigationIcon = {
                    if (showBack) {
                        IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") }
                    }
                },
                actions = {
                    if (terminal != null) {
                        IconButton(onClick = { onOpenTerm(key, terminal.title) }) {
                            Icon(Icons.Default.Terminal, contentDescription = "Open terminal")
                        }
                    }
                    if (activeMachine != null) {
                        LiveMachineToolbarAction(
                            machine = activeMachine,
                            active = showLiveMachine,
                            onClick = { showLiveMachine = !showLiveMachine },
                        )
                    }
                    if (flatItems.isNotEmpty()) {
                        IconButton(onClick = { promptsOnly = !promptsOnly }) {
                            Icon(
                                Icons.Default.FilterList,
                                contentDescription = "Prompts only",
                                tint = if (promptsOnly) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                    }
                    if (transcript?.hasActivityPanel == true) {
                        IconButton(onClick = { showActivityPanel = true }) {
                            Icon(Icons.Default.Layers, contentDescription = "Agent activity panel")
                        }
                    }
                    transcript?.usage?.let { usage ->
                        ContextRing(percent = usage.percent, onClick = { showSessionSheet = true })
                    } ?: run {
                        if (terminal == null) {
                            IconButton(onClick = { showSessionSheet = true }) {
                                Icon(Icons.Default.Tune, contentDescription = "Session settings")
                            }
                        }
                    }
                },
            )

            // Session subtitle ribbon ("Claude Opus · Default")
            transcript?.let { tr ->
                val modelName = tr.options.firstOrNull { it.category == OptionCategory.MODEL }?.let { opt ->
                    (opt.kind as? OptionKind.Select)?.let { sel -> sel.choices.firstOrNull { it.id == sel.current }?.name ?: sel.current }
                }
                val modeName = tr.modes?.let { m -> m.available.firstOrNull { it.id == m.current }?.name }
                val ribbon = listOfNotNull(tr.agent, modelName, modeName).joinToString(" · ")
                AnimatedVisibility(
                    visible = !hideSessionRibbon,
                    enter = expandVertically() + fadeIn(),
                    exit = shrinkVertically() + fadeOut(),
                ) {
                    Surface(
                        color = MaterialTheme.colorScheme.surfaceContainerLow,
                        modifier = Modifier.fillMaxWidth().clickable { if (terminal == null) showSessionSheet = true },
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 6.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            if (tr.answering) WorkingOrbit(size = 11.dp)
                            Text(ribbon, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                            if (tr.runningActivities > 0) {
                                Text("${tr.runningActivities} running", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                            }
                            if (favoriteKey != null) {
                                IconButton(onClick = { toggleFavorite() }, modifier = Modifier.size(32.dp)) {
                                    Icon(
                                        if (isFavorite) Icons.Default.Star else Icons.Default.StarOutline,
                                        contentDescription = if (isFavorite) "Remove from Favorites" else "Add to Favorites",
                                        tint = if (isFavorite) SheprdColors.PrWaiting else MaterialTheme.colorScheme.onSurfaceVariant,
                                        modifier = Modifier.size(20.dp),
                                    )
                                }
                            }
                        }
                    }
                }
            }

            // Live VM session preview card (zero frames fetched while collapsed)
            if (showLiveMachine && activeMachine != null) {
                LiveMachineCard(
                    fleet = fleet,
                    device = key.device,
                    machine = activeMachine,
                    state = liveMachineState,
                    expanded = expandLiveMachine,
                    onExpand = { expandLiveMachine = true },
                    onClose = {
                        expandLiveMachine = false
                        showLiveMachine = false
                    },
                )
            }
            if (expandLiveMachine && activeMachine != null) {
                LiveMachineFullScreenDialog(
                    fleet = fleet,
                    device = key.device,
                    machine = activeMachine,
                    state = liveMachineState,
                    onDismiss = { expandLiveMachine = false },
                )
            }

            // Transcript document body
            Box(modifier = Modifier.weight(1f).fillMaxWidth()) {
                when {
                    transcript == null && chatState.problem != null -> {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                            EmptyStateView(
                                title = "Can't show this conversation",
                                subtitle = chatState.problem!!,
                                icon = Icons.Rounded.CloudOff,
                                accent = MaterialTheme.colorScheme.error,
                                primaryActionLabel = if (terminal != null) "Open Terminal" else null,
                                primaryActionIcon = if (terminal != null) Icons.Rounded.Terminal else null,
                                onPrimaryAction = if (terminal != null) {
                                    { onOpenTerm(key, terminal.title) }
                                } else null,
                            )
                        }
                    }

                    transcript == null -> {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
                    }

                    else -> {
                        LazyColumn(
                            state = listState,
                            modifier = Modifier.fillMaxSize().nestedScroll(ribbonScrollConnection),
                            contentPadding = PaddingValues(16.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            if (flatItems.isEmpty() && transcript.entries.isEmpty() && transcript.permissions.isEmpty() && transcript.queued.isEmpty()) {
                                item(key = "chat-empty", contentType = "empty") {
                                    EmptyStateView(
                                        title = "Start the conversation",
                                        subtitle = "Send a prompt below to get this agent working.",
                                        icon = Icons.Rounded.AutoAwesome,
                                        accent = MaterialTheme.colorScheme.primary,
                                        compact = true,
                                        modifier = Modifier.padding(top = 36.dp),
                                    )
                                }
                            }
                            items(flatItems, key = { it.key }, contentType = { it.contentType }) { row ->
                                when (row) {
                                    is ChatListItem.Prompt -> {
                                        Surface(
                                            color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.55f),
                                            shape = MaterialTheme.shapes.large,
                                            modifier = Modifier.fillMaxWidth().padding(top = 4.dp),
                                        ) {
                                            Text(
                                                text = row.text,
                                                style = MaterialTheme.typography.titleSmall.copy(fontWeight = FontWeight.SemiBold),
                                                modifier = Modifier.padding(14.dp),
                                            )
                                        }
                                    }

                                    is ChatListItem.Tools -> ToolStepsCard(row.tools)

                                    is ChatListItem.MarkdownRow -> MarkdownBlockItem(row.block) { url ->
                                        val shared = SharedFileLink.parse(url)
                                        if (shared != null) activeSharedFile = shared
                                        else openWebLink(context, url, settings.linkOpening)
                                    }

                                    is ChatListItem.BubbleRow -> BubbleEffectView(row.effect, row.blocks) { url ->
                                        val shared = SharedFileLink.parse(url)
                                        if (shared != null) activeSharedFile = shared
                                        else openWebLink(context, url, settings.linkOpening)
                                    }

                                    is ChatListItem.InteractionRow -> AgentInteractionCard(row.interaction) { reply ->
                                        scope.launch { fleet.sendChatCommand(key, ChatCommand.Prompt(reply)) }
                                    }

                                    is ChatListItem.ReplayEffectRow -> {
                                        TextButton(onClick = { activeScreenEffect = row.effect }) {
                                            Icon(Icons.Default.Replay, contentDescription = null, modifier = Modifier.size(14.dp))
                                            Spacer(Modifier.width(4.dp))
                                            Text("Replay ${row.effect.label}", style = MaterialTheme.typography.labelSmall)
                                        }
                                    }

                                    is ChatListItem.NoticeRow -> {
                                        Surface(
                                            color = MaterialTheme.colorScheme.surfaceVariant,
                                            shape = MaterialTheme.shapes.medium,
                                            modifier = Modifier.fillMaxWidth(),
                                        ) {
                                            Text(row.text, style = MaterialTheme.typography.bodySmall, modifier = Modifier.padding(10.dp))
                                        }
                                    }

                                    is ChatListItem.TurnFooter -> {
                                        Text(
                                            text = row.text,
                                            style = MaterialTheme.typography.labelSmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                                            modifier = Modifier.padding(bottom = 4.dp),
                                        )
                                    }
                                }
                            }

                            // Waiting permissions at bottom of document
                            if (transcript.permissions.isNotEmpty() && item != null) {
                                items(transcript.permissions, key = { "perm:${it.id}" }, contentType = { "perm" }) { perm ->
                                    AnswerCard(
                                        item = item,
                                        question = perm,
                                        activity = activity,
                                        onOpenChat = {},
                                        onAnswer = { opt -> fleet.sendChatCommand(key, ChatCommand.Answer(perm.id, opt.id)) },
                                        onAnswerQuestion = { answers -> fleet.sendChatCommand(key, ChatCommand.AnswerQuestion(perm.id, answers)) },
                                    )
                                }
                            }

                            // Queued / steered prompts
                            if (transcript.queued.isNotEmpty()) {
                                item(key = "queued") {
                                    Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh)) {
                                        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                            Text("Queued (${transcript.queued.size})", style = MaterialTheme.typography.labelLarge)
                                            transcript.queued.forEach { q ->
                                                Row(verticalAlignment = Alignment.CenterVertically) {
                                                    Text(q.text, style = MaterialTheme.typography.bodySmall, modifier = Modifier.weight(1f), maxLines = 2, overflow = TextOverflow.Ellipsis)
                                                    if (!q.steered) {
                                                        TextButton(onClick = { scope.launch { fleet.sendChatCommand(key, ChatCommand.SendNow(q.id)) } }) { Text("Send now") }
                                                        IconButton(onClick = { scope.launch { fleet.sendChatCommand(key, ChatCommand.Unqueue(q.id)) } }) {
                                                            Icon(Icons.Default.Close, contentDescription = "Withdraw", modifier = Modifier.size(16.dp))
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                if (transcript != null) {
                    JumpToLatestFab(
                        listState = listState,
                        modifier = Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = 8.dp),
                    )
                }
            }

            // Slash command suggestions bar
            val slashMatches = remember(draft, transcript?.commands) {
                if (draft.startsWith("/")) {
                    val needle = draft.removePrefix("/").lowercase()
                    transcript?.commands.orEmpty().filter { needle.isEmpty() || needle in it.name.lowercase() }.take(6)
                } else emptyList()
            }
            if (slashMatches.isNotEmpty()) {
                LazyRow(
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 4.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(slashMatches, key = { it.name }) { cmd ->
                        AssistChip(
                            onClick = { draft = "/${cmd.name} " },
                            label = { Text("/${cmd.name}") },
                        )
                    }
                }
            }

            if (sendError != null) {
                Text(sendError!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
            }

            transcript?.auth?.let { authPrompt ->
                AgentAuthCard(
                    auth = authPrompt,
                    onCommand = { cmd ->
                        scope.launch { fleet.sendChatCommand(key, cmd) }
                    },
                )
            }

            // Composer bar (Material 3 expressive)
            Surface(
                tonalElevation = 3.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
                    val shownNext = nextStep?.takeUnless { sending }
                    if (shownNext != null) {
                        NextStepPill(
                            text = shownNext.text,
                            onSend = {
                                if (settings.haptics) {
                                    view.performHapticFeedback(
                                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.CONFIRM
                                        else HapticFeedbackConstants.VIRTUAL_KEY,
                                    )
                                }
                                submit(shownNext.text, emptyList()) { NextStepDismissals.dismiss(key, shownNext.entry) }
                            },
                            onEdit = {
                                draft = shownNext.text
                                composerFocus.requestFocus()
                                keyboard?.show()
                            },
                            onDismiss = { NextStepDismissals.dismiss(key, shownNext.entry) },
                            modifier = Modifier.padding(bottom = 8.dp),
                        )
                    }
                    if (pickedImages.isNotEmpty()) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            Text("${pickedImages.size} photo(s) ready", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.primary)
                            TextButton(onClick = { pickedImages = emptyList() }) { Text("Clear") }
                        }
                    }
                    Row(verticalAlignment = Alignment.Bottom, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        IconButton(onClick = {
                            photoPicker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                        }) {
                            Icon(Icons.Default.AttachFile, contentDescription = "Attach photos")
                        }
                        OutlinedTextField(
                            value = draft,
                            onValueChange = { next ->
                                draft = if (next.endsWith(" ")) {
                                    val (expanded, matchedId) = settings.shortcuts.expandWithMatch(next.dropLast(1))
                                    if (matchedId != null) {
                                        scope.launch {
                                            fleet.repository.updateSettings { s ->
                                                s.copy(shortcuts = s.shortcuts.recordingUse(matchedId, System.currentTimeMillis()))
                                            }
                                        }
                                    }
                                    "$expanded "
                                } else {
                                    next
                                }
                            },
                            placeholder = { Text(if (transcript?.readOnly == true) "Send to terminal…" else "Message ${transcript?.agent ?: "agent"}…") },
                            maxLines = 5,
                            shape = MaterialTheme.shapes.large,
                            modifier = Modifier.weight(1f).focusRequester(composerFocus),
                        )
                        if (transcript?.answering == true && draft.isBlank()) {
                            FilledIconButton(
                                onClick = { scope.launch { fleet.sendChatCommand(key, ChatCommand.Cancel) } },
                                colors = IconButtonDefaults.filledIconButtonColors(containerColor = SheprdColors.StatusBlocked),
                            ) {
                                Icon(Icons.Default.Stop, contentDescription = "Stop turn")
                            }
                        } else {
                            FilledIconButton(
                                enabled = !sending && (draft.isNotBlank() || pickedImages.isNotEmpty()),
                                onClick = {
                                    submit(draft.trim(), pickedImages) {
                                        draft = ""
                                        pickedImages = emptyList()
                                    }
                                },
                            ) {
                                Icon(Icons.AutoMirrored.Filled.Send, contentDescription = "Send")
                            }
                        }
                    }
                }
            }
        }

        ScreenEffectOverlay(effect = activeScreenEffect, onFinished = { activeScreenEffect = null })
    }

    if (showSessionSheet && transcript != null) {
        SessionSettingsSheet(
            transcript = transcript,
            canFavorite = favoriteKey != null,
            isFavorite = isFavorite,
            onToggleFavorite = { toggleFavorite() },
            onDismiss = { showSessionSheet = false },
            onCommand = { cmd -> scope.launch { fleet.sendChatCommand(key, cmd) } },
        )
    }

    if (showActivityPanel && transcript != null) {
        AgentActivityPanelSheet(
            transcript = transcript,
            onDismiss = { showActivityPanel = false },
            onStopActivity = { callId -> scope.launch { fleet.sendChatCommand(key, ChatCommand.StopActivity(callId)) } },
        )
    }

    activeSharedFile?.let { shared ->
        SharedFileSheet(
            fleet = fleet,
            deviceId = key.device,
            file = shared,
            onDismiss = { activeSharedFile = null },
        )
    }
}

@Composable
private fun ToolStepsCard(tools: List<Tool>) {
    var toolsExpanded by remember { mutableStateOf(false) }

    Card(
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
        modifier = Modifier.fillMaxWidth().clickable { toolsExpanded = !toolsExpanded },
    ) {
        Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Default.Build, contentDescription = null, modifier = Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
                Text(
                    if (tools.size == 1) tools.first().title else "${tools.size} tool steps · ${tools.last().title}",
                    style = MaterialTheme.typography.labelLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Icon(if (toolsExpanded) Icons.Default.ExpandLess else Icons.Default.ExpandMore, contentDescription = null)
            }
            if (toolsExpanded) {
                HorizontalDivider()
                tools.forEach { tool ->
                    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            val statusColor = when (tool.status) {
                                ToolStatus.COMPLETED -> SheprdColors.StatusDone
                                ToolStatus.FAILED -> SheprdColors.StatusBlocked
                                else -> SheprdColors.StatusWorking
                            }
                            Text("●", color = statusColor)
                            Text(tool.title, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.Medium)
                        }
                        tool.content.forEach { content ->
                            when (content) {
                                is ToolContent.Text -> Text(
                                    content.text.take(400),
                                    style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                is ToolContent.Diff -> Text(
                                    "diff: ${content.path}",
                                    style = MaterialTheme.typography.labelSmall.copy(fontFamily = FontFamily.Monospace),
                                    color = MaterialTheme.colorScheme.primary,
                                )
                                else -> {}
                            }
                        }
                    }
                }
            }
        }
    }
}

private fun formatTurnDuration(durationMs: Long): String {
    val totalSecs = durationMs / 1000.0
    if (totalSecs < 60.0) return "%.1fs".format(totalSecs)
    val mins = (totalSecs / 60).toLong()
    val remSecs = (totalSecs % 60).toLong()
    return "${mins}m ${remSecs}s"
}

private fun formatCompactCount(value: Long): String = when {
    value >= 1_000_000L -> "%.1fM".format(value / 1_000_000.0)
    value >= 1_000L -> "%.1fK".format(value / 1_000.0)
    else -> value.toString()
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
private fun SessionSettingsSheet(
    transcript: Transcript,
    canFavorite: Boolean,
    isFavorite: Boolean,
    onToggleFavorite: () -> Unit,
    onDismiss: () -> Unit,
    onCommand: (ChatCommand) -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        Column(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Session Settings", style = MaterialTheme.typography.titleLarge)
                if (canFavorite) {
                    IconButton(onClick = onToggleFavorite) {
                        Icon(
                            if (isFavorite) Icons.Default.Star else Icons.Default.StarOutline,
                            contentDescription = if (isFavorite) "Remove from Favorites" else "Add to Favorites",
                            tint = if (isFavorite) SheprdColors.PrWaiting else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }

            ListItem(
                headlineContent = { Text("Auto-accept tool calls") },
                supportingContent = { Text("Automatically approves permission prompts in this chat.") },
                trailingContent = {
                    Switch(checked = transcript.autoAccept, onCheckedChange = { onCommand(ChatCommand.SetAutoAccept(it)) })
                },
            )

            transcript.modes?.let { modes ->
                Text("Mode", style = MaterialTheme.typography.labelLarge)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    modes.available.forEach { mode ->
                        FilterChip(
                            selected = mode.id == modes.current,
                            onClick = { onCommand(ChatCommand.SetMode(mode.id)) },
                            label = { Text(mode.name) },
                        )
                    }
                }
            }

            transcript.options.forEach { opt ->
                Text(opt.name, style = MaterialTheme.typography.labelLarge)
                when (val k = opt.kind) {
                    is OptionKind.Select -> {
                        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            k.choices.forEach { choice ->
                                FilterChip(
                                    selected = choice.id == k.current,
                                    onClick = { onCommand(ChatCommand.SetOptionChoice(opt.id, choice.id)) },
                                    label = { Text(choice.name) },
                                )
                            }
                        }
                    }

                    is OptionKind.Toggle -> {
                        Switch(checked = k.current, onCheckedChange = { onCommand(ChatCommand.SetOptionToggle(opt.id, it)) })
                    }
                }
            }

            transcript.harnesses?.takeIf { it.available.size > 1 }?.let { harnesses ->
                Text("Switch Agent", style = MaterialTheme.typography.labelLarge)
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    harnesses.available.forEach { h ->
                        FilterChip(
                            selected = h == harnesses.current,
                            enabled = !transcript.answering,
                            onClick = { onCommand(ChatCommand.SetAgent(h)) },
                            label = { Text(h.replaceFirstChar { it.uppercaseChar() }) },
                        )
                    }
                }
            }

            Spacer(Modifier.height(20.dp))
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AgentActivityPanelSheet(
    transcript: Transcript,
    onDismiss: () -> Unit,
    onStopActivity: (String) -> Unit,
) {
    ModalBottomSheet(onDismissRequest = onDismiss) {
        LazyColumn(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp),
            contentPadding = PaddingValues(bottom = 24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            item { Text("Agent Activity", style = MaterialTheme.typography.titleLarge) }

            val subagents = transcript.activityGroup(AgentActivityKind.SUBAGENT)
            if (!subagents.isEmpty) {
                item { Text("Sub-agents", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                items(subagents.running + subagents.ended, key = { it.callId }) { act ->
                    ListItem(
                        headlineContent = { Text(act.label) },
                        supportingContent = { Text(act.detail ?: act.state.wire) },
                        trailingContent = {
                            if (act.isRunning && act.stoppable) {
                                TextButton(onClick = { onStopActivity(act.callId) }) { Text("Stop") }
                            }
                        },
                    )
                }
            }

            if (transcript.plan.isNotEmpty()) {
                item { Text("Plan", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                items(transcript.plan) { step ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(
                            if (step.status == PlanStatus.COMPLETED) Icons.Default.CheckCircle else Icons.Default.Schedule,
                            contentDescription = null,
                            tint = if (step.status == PlanStatus.COMPLETED) SheprdColors.StatusDone else SheprdColors.StatusWorking,
                            modifier = Modifier.size(18.dp),
                        )
                        Text(step.content, style = MaterialTheme.typography.bodyMedium)
                    }
                }
            }

            val changed = transcript.changedFiles
            if (changed.isNotEmpty()) {
                item { Text("Changed Files (${changed.size})", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                items(changed, key = { it.path }) { f ->
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(Icons.Default.Folder, contentDescription = null, modifier = Modifier.size(16.dp))
                        Text(f.path, style = MaterialTheme.typography.bodySmall.copy(fontFamily = FontFamily.Monospace))
                    }
                }
            }

            if (transcript.pullRequests.isNotEmpty()) {
                item { Text("Pull Requests", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.primary) }
                items(transcript.pullRequests, key = { it.url }) { pr ->
                    Text("${pr.repo}#${pr.number}", style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
    }
}
