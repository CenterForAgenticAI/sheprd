package org.sheprd.remote.ui.chat

import android.net.Uri
import android.os.Build
import android.view.HapticFeedbackConstants
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imeAnimationTarget
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Replay
import androidx.compose.material.icons.rounded.CloudOff
import androidx.compose.material.icons.rounded.Terminal
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.nestedscroll.NestedScrollConnection
import androidx.compose.ui.input.nestedscroll.NestedScrollSource
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.repeatOnLifecycle
import java.io.IOException
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import org.sheprd.github.GitHubPullSummary
import org.sheprd.model.AgentRoute
import org.sheprd.model.ChatCommand
import org.sheprd.model.ChatCreditTrigger
import org.sheprd.model.FileLink
import org.sheprd.model.Home
import org.sheprd.model.ComposerChoice
import org.sheprd.model.NextStep
import org.sheprd.model.NextSuggestion
import org.sheprd.model.PaneKey
import org.sheprd.model.RowText
import org.sheprd.model.ScreenEffect
import org.sheprd.model.ScreenLink
import org.sheprd.model.SharedFileLink
import org.sheprd.model.Transcript
import org.sheprd.model.TranscriptStatus
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.ui.design.RunningLine
import org.sheprd.remote.ui.design.RunningWork
import org.sheprd.remote.ui.design.TimeLimitSheet
import org.sheprd.remote.ui.design.TimerAction
import org.sheprd.terminal.TermInput
import org.sheprd.remote.data.ChatCreditFeed
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.loadChatCredit
import org.sheprd.remote.ui.DetailRoute
import org.sheprd.remote.ui.chat.component.ChatComponents
import org.sheprd.remote.ui.chat.component.ComponentKey
import org.sheprd.remote.ui.components.ContextRing
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.components.JumpToLatestFab
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.design.AnswerCard
import org.sheprd.remote.ui.design.ComposerAction
import org.sheprd.remote.ui.design.RoleByline
import org.sheprd.remote.ui.design.RoleSwitchLine
import org.sheprd.remote.ui.design.fill
import org.sheprd.remote.ui.design.rememberReduceMotion

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ChatScreen(
    fleet: FleetController,
    key: PaneKey,
    fallbackTitle: String,
    expectedThread: String?,
    activity: FragmentActivity?,
    showBack: Boolean = true,
    onBack: () -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
    onOpenIssue: (org.sheprd.github.GitHubIssueSummary) -> Unit,
    onOpenPullRequest: (GitHubPullSummary) -> Unit,
    onWatch: (org.sheprd.model.ChatPullRequest) -> Unit,
    onOpenRoute: (AgentRoute) -> Unit,
    onOpenFiles: (DetailRoute.Files) -> Unit = {},
) {
    // Scope observation strictly to this chat's metadata so unrelated workspace updates across
    // the fleet never recompose an open conversation.
    val metaFlow = remember(key, fallbackTitle) {
        fleet.state.map { chatMeta(it, key, fallbackTitle) }.distinctUntilChanged()
    }
    val initialMeta = remember(metaFlow) { chatMeta(fleet.state.value, key, fallbackTitle) }
    val meta by metaFlow.collectAsState(initial = initialMeta)
    val settings by fleet.settings.collectAsState()
    var chatFlow by remember(key, fleet) { mutableStateOf(fleet.chatState(key)) }
    val chatState by chatFlow.collectAsState()
    // Keep the home feed for notifications, but stream the transcript only while visible.
    LifecycleStartEffect(key, fleet) {
        chatFlow = fleet.observeChat(key)
        ChatComponents.store.enter(key)
        onStopOrDispose {
            fleet.closeChat(key)
            ChatVideos.pause(key)
            ChatComponents.store.leave(key)
        }
    }
    if (expectedThread != null && (!meta.homeLive || chatState.stale || !chatState.connected ||
            !ScreenLink.matches(meta.item?.chat?.summary, expectedThread, chatState.cursor?.epoch))
    ) {
        val loading = chatState.refreshing && meta.homeLive
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
            EmptyStateView(
                title = if (loading) "Verifying chat…" else "Can’t verify this chat",
                subtitle = if (loading) "Waiting for the current conversation." else "Reconnect or open a fresh link.",
                primaryActionLabel = "Back", onPrimaryAction = onBack,
            )
        }
        return
    }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val listState = rememberLazyListState()

    val item = meta.item
    val terminal = meta.terminal
    val workspace = meta.workspace
    val activeMachine = meta.activeMachine
    // Kept once seen, so an answered card shows its receipt until the chat is left.
    val askedSecrets = remember(key) { mutableStateListOf<Home.Secret>() }
    LaunchedEffect(askedSecrets, meta.secrets) {
        askedSecrets += meta.secrets.filter { new -> askedSecrets.none { it.id == new.id } }
    }
    val title = meta.title
    val favoriteKey = item?.key ?: terminal?.let { t -> t.agent?.pane?.let { PaneKey(t.computer.device, it) } }
    val isFavorite = item?.favorite ?: terminal?.favorite ?: false
    val transcript = chatState.transcript
    val contextScope = item?.takeIf { transcript?.readOnly == false && !fleet.state.value.demoMode }
        ?.let { ContextScope(fleet, it, chatState.cursor?.epoch.orEmpty()) }
    val review = rememberReview(fleet, chatState, workspace, title, contextScope, onOpenPullRequest) { chatFlow.value }
    var queuedEdit by remember(key) { mutableStateOf<MessageEdit?>(null) }
    queuedEdit?.let { edit ->
        if (!edit.folded) HostMessageEditor(fleet, key, chatState, edit) { queuedEdit = null }
    }

    var promptsOnly by remember(key) { mutableStateOf(false) }
    var hideSessionRibbon by remember { mutableStateOf(false) }
    var composerFocused by remember(key) { mutableStateOf(false) }
    val typing = composerFocused && WindowInsets.imeAnimationTarget.getBottom(LocalDensity.current) > 0
    var continuation by rememberContinuation(key)
    fun fork(request: org.sheprd.model.ContinueRequest) {
        workspace?.let { continuation = ContinuationDestination(WorkspaceKey(key.device, it.id), key.pane, request) }
    }
    var showMove by remember(key) { mutableStateOf(false) }
    var showSessionSheet by remember { mutableStateOf(false) }
    // The agent picked while this chat's agent answered, switched to once that turn ends.
    val nextAgents by fleet.agentPicks.next.collectAsState()
    var showActivityPanel by remember { mutableStateOf(false) }
    var showDevices by remember(key) { mutableStateOf(false) }
    if (showDevices) {
        DeviceViewer(fleet, key, meta.devices, meta.computerName, meta.link == MachineLinkState.ONLINE) { showDevices = false }
    }
    var showLiveMachine by remember { mutableStateOf(false) }
    var expandLiveMachine by remember { mutableStateOf(false) }
    val liveMachineState = remember(key) { LiveMachineViewerState() }
    LaunchedEffect(key.device, activeMachine?.name, activeMachine?.hostId) {
        liveMachineState.syncTarget(key.device, activeMachine)
    }
    var activeScreenEffect by remember { mutableStateOf<ScreenEffect?>(null) }
    var activeSharedFile by remember { mutableStateOf<SharedFileLink?>(null) }
    // A link tapped in a reply, in prose or on an action button: a shared file opens its sheet,
    // a screen link opens that screen, and a file link opens the remote file viewer.
    val openChatLink: (String) -> Unit = { url ->
        val shared = SharedFileLink.parse(url)
        val screen = ScreenLink.parse(url)
        val file = if (shared == null && screen == null) FileLink.parse(url) else null
        when {
            shared != null -> activeSharedFile = shared
            screen != null -> when (val opening = ChatLinkOpening.of(screen, key.device, fleet.state.value.machines)) {
                is ChatLinkOpening.Opens -> onOpenRoute(opening.route)
                is ChatLinkOpening.Refused -> fleet.notify(opening.message)
            }
            file != null -> when (val opening = ChatFileOpening.of(file, key.device, workspace, fleet.state.value.machines)) {
                is ChatFileOpening.Opens -> onOpenFiles(opening.route)
                is ChatFileOpening.Refused -> fleet.notify(opening.message)
            }
            else -> openWebLink(context, url, settings.linkOpening)
        }
    }
    var openedPicture by remember(key) { mutableStateOf<Long?>(null) }
    // Kept per pane outside this screen, so leaving the chat or rotating keeps the message.
    val draftText = remember(key) { ChatDrafts.text(key) }
    val draftImages = remember(key) { ChatDrafts.images(key) }
    var draft by draftText
    var pickedImages by draftImages
    var recent by remember(key) { mutableStateOf<String?>(null) }
    val saved by fleet.outbox.rows.collectAsState()
    val waiting = saved.filter { it.message.key == key && it.message.pin == meta.pin && !it.expired }
    val online = meta.link == MachineLinkState.ONLINE && chatState.connected
    val lifecycle = androidx.lifecycle.compose.LocalLifecycleOwner.current.lifecycle
    var sending by remember(key) { mutableStateOf(false) }
    // A copied photo is still being read; nothing is sent until it has joined the message.
    var pasting by remember(key) { mutableStateOf(false) }
    var sendError by remember { mutableStateOf<String?>(null) }
    val composerFocus = remember { FocusRequester() }
    val keyboard = LocalSoftwareKeyboardController.current
    val focusManager = LocalFocusManager.current
    val view = LocalView.current
    val ribbonThresholdPx = with(LocalDensity.current) { 28.dp.toPx() }
    val ribbonScrollConnection = remember(ribbonThresholdPx, keyboard, focusManager) {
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
                    // Scrolling back through the chat puts the keyboard away, as in
                    // Messages; clearing focus lets a tap on the composer bring it back.
                    keyboard?.hide()
                    focusManager.clearFocus()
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

    val picker = remember(key) { DraftPicker(key) }
    val contexts = ChatDrafts[key].context

    // Sends the composer's text and pictures, or types the text into a read-only chat's terminal.
    fun submit(text: String, uris: List<Uri>, includeContext: Boolean = false, typed: Boolean = false, onFailed: () -> Unit = {}, onSent: () -> Unit) {
        if (sending) return
        if (transcript?.readOnly == true && terminal == null) return
        if (!includeContext && text.trim() == "/resume" && uris.isEmpty() && transcript?.readOnly == false && workspace != null) {
            continuation = ContinuationDestination(WorkspaceKey(key.device, workspace.id), key.pane)
            onSent()
            return
        }
        sending = true
        sendError = null
        scope.launch {
            val err = if (meta.pin == null && !fleet.state.value.demoMode) {
                "Wait for the paired computer."
            } else if (includeContext && !online) {
                "Reconnect to this chat before sending context."
            } else if (includeContext) {
                sendWithContext(context, picker, contextScope, text, uris, contexts)
            } else if (transcript?.readOnly == true && chatState.stale) {
                "Wait for the terminal to reconnect."
            } else if (transcript?.readOnly == true) {
                fleet.sendTerm(key, TermInput.pastes(text) + TermInput.Send.Keys(listOf("enter")))
            } else {
                val imgs = try {
                    org.sheprd.remote.data.readPictures(context, uris)
                } catch (_: Exception) {
                    sendError = "Couldn’t read every picture. Reattach them or choose smaller images."
                    sending = false
                    return@launch
                }
                val pin = meta.pin
                val cursor = chatState.cursor
                val ordinary = !text.trimStart().startsWith("/") && transcript?.auth == null &&
                    transcript?.permissions.isNullOrEmpty()
                if (pin != null && (!online || waiting.isNotEmpty() || (ordinary && transcript?.promptDelivery == true))) {
                    if (!ordinary || cursor == null || transcript == null || meta.link == MachineLinkState.REVOKED) {
                        "Wait for the live chat before sending commands or answering questions."
                    } else {
                        val target = org.sheprd.remote.data.DeliveryTarget.of(transcript, cursor)
                        val message = org.sheprd.remote.data.PhonePrompt(key, pin, cursor, target, text)
                        val row = org.sheprd.remote.data.SavedPrompt(message, imgs)
                        if (fleet.outbox.enqueue(row)) {
                            // A damaged record may be an earlier send in this chat.
                            val clear = waiting.isEmpty() && fleet.outbox.unreadable.value.isEmpty()
                            recent = row.id.takeIf { typed && !online && clear }
                            if (online && clear && transcript.promptDelivery) {
                                scope.launch {
                                    if (lifecycle.currentState == androidx.lifecycle.Lifecycle.State.RESUMED) {
                                        fleet.outbox.deliver(fleet, listOf(row), target, active = {
                                            lifecycle.currentState == androidx.lifecycle.Lifecycle.State.RESUMED
                                        })
                                    }
                                }
                            }
                            null
                        } else "Couldn’t save this message. Your draft was kept."
                    }
                } else fleet.uploadAndPrompt(key, text, imgs)
            }
            if (err == null) {
                onSent()
            } else {
                sendError = err
                onFailed()
            }
            ClipboardPictures.discard(context, uris - pickedImages.toSet())
            sending = false
        }
    }

    val dismissedNext = NextStepDismissals.of(key)
    val textOnly = pickedImages.isEmpty() && contexts.isEmpty()
    val composerEmpty = draft.isBlank() && textOnly
    val (dictation, dictate) = rememberDictation(key, { draft }, { draft = it }, { sendError = it })
    var nextDraft by remember(key) { mutableStateOf<NextStep.Draft?>(null) }
    val adding = nextDraft?.takeIf { draft.isNotEmpty() && it.text == draft }
    val composerIdle = textOnly && !dictation.active && (draft.isBlank() || adding != null)
    val liveSteps = item?.chat?.recommendations.takeIf { online }
    val nextStep = remember(transcript, composerIdle, dismissedNext, liveSteps, settings.shortcuts) {
        NextStep.shown(
            transcript, composerEmpty = composerIdle, dismissedEntry = dismissedNext?.entry,
            live = liveSteps, hidden = dismissedNext?.hints.orEmpty(), shortcuts = settings.shortcuts,
            isAutomatic = { AutomaticUpdates.of(it) != null },
        )
    }
    // Plan credit: the line under the composer, the factors in the settings, and a model for the draft.
    val creditFeed = remember(key) { ChatCreditFeed { words -> fleet.loadChatCredit(key, words) } }
    val credit by creditFeed.credit.collectAsState()
    LaunchedEffect(creditFeed, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { creditFeed.run() }
    }
    val creditTrigger = remember(transcript?.options, transcript?.status, transcript?.answering, transcript?.readOnly) {
        transcript?.takeUnless { it.readOnly }?.let(ChatCreditTrigger::of)
    }
    LaunchedEffect(creditTrigger, draft) { creditTrigger?.let { creditFeed.offer(it, draft) } }
    // A suggested text shortcut shows as its label and sends its text; one this phone lacks is left out.
    val offered = remember(nextStep, settings.shortcuts) {
        nextStep?.let { NextSuggestion.resolve(it.suggestions, settings.shortcuts) }.orEmpty()
    }

    val nextSuggestions = if (adding != null && nextStep != null) adding.remaining(nextStep, offered) else offered

    val photoPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.PickMultipleVisualMedia(maxItems = MAX_CHAT_PICTURES),
    ) { uris -> if (uris.isNotEmpty()) pickedImages = withPictures(pickedImages, uris) }

    fun pastePhotos() {
        if (pasting) return
        pasting = true
        sendError = null
        scope.launch {
            try {
                val pasted = ClipboardPictures.paste(context, MAX_CHAT_PICTURES - pickedImages.size)
                pickedImages = withPictures(pickedImages, pasted)
                ClipboardPictures.discard(context, pasted - pickedImages.toSet())
            } catch (e: IOException) {
                sendError = e.message
            } finally {
                pasting = false
            }
        }
    }

    val historyEnabled = !chatState.stale && meta.link == MachineLinkState.ONLINE
    val earlier = rememberEarlierMessages(key, chatState.cursor?.epoch, transcript, promptsOnly, historyEnabled) { epoch, before ->
        fleet.earlierPage(key, epoch, before)
    }
    val header = earlier?.takeUnless { it.history.endFor(promptsOnly) == org.sheprd.model.ChatHistory.End.COMPLETE }
    val headerCount = if (header == null) 0 else 1
    val history = earlier?.history
    val displayed = remember(history, transcript?.entries, promptsOnly) {
        val live = transcript?.entries.orEmpty()
        val prefix = history?.entries.orEmpty()
        val archive = if (promptsOnly) history?.olderPrompts.orEmpty() else emptyList()
        if (prefix.isEmpty() && archive.isEmpty()) live else archive + prefix + live
    }
    val openedRuns = remember(key) { mutableStateOf(emptySet<Long>()) }
    val flatItems = rememberChatRows(
        fleet, key, listState, displayed, promptsOnly, history?.entries?.firstOrNull()?.id,
        headerCount, openedRuns, transcript?.session, transcript?.roles,
    )

    // Components whose message went stop; "prompts only" hides them without ending them.
    LaunchedEffect(flatItems, transcript?.entries?.isEmpty()) {
        heldComponents(transcript?.entries, flatItems, promptsOnly)?.let { ChatComponents.store.retain(key, it) }
    }
    ChatVideosOf(key)
    // A result a component put in the message box is the person's to send.
    LaunchedEffect(key) {
        ChatComponents.offered(key).collect {
            composerFocus.requestFocus()
            keyboard?.show()
        }
    }

    // A command one asked for after a tap runs at once, where the chat runs.
    val chatNow by rememberUpdatedState(transcript)
    LaunchedEffect(key) {
        ChatComponents.asked(key).collect { line ->
            when {
                chatNow?.readOnly != false -> sendError = "Reconnect to this chat before running a command."
                chatNow?.runsCommands != true -> sendError = "This chat cannot run commands. Start a new chat to use that."
                else -> fleet.runCommand(key, line)
            }
        }
    }

    // Pin the prompt of whichever response is currently scrolled into view so a single tap
    // jumps straight back to its start, across turns and even when the title repeats the prompt.
    val latestPromptIndex = remember(flatItems) { flatItems.indexOfLast { it is ChatListItem.Prompt } }
    val stickyPrompt by remember(flatItems, headerCount) {
        derivedStateOf { ChatTitle.stickyPrompt(flatItems, listState.firstVisibleItemIndex - headerCount) }
    }
    val roles = rememberChatRole(key, transcript, settings.agentRoles) { brief ->
        fleet.sendChatCommand(key, ChatCommand.SetRole(brief)).also { sendError = it ?: sendError }
    }
    val timer = rememberChatTimer(key, transcript) { command ->
        fleet.sendChatCommand(key, command).also { sendError = it ?: sendError }
    }
    var showTimerSheet by remember(key) { mutableStateOf(false) }
    var showRoleSheet by remember(key) { mutableStateOf(false) }
    val ribbonLine = transcript?.ribbonLine
    // Read from the transcript, not the rows still being laid out, so the bar opens settled.
    val latestPrompt = remember(transcript?.entries) { ChatTitle.latestPrompt(transcript?.entries.orEmpty()) }
    val firstPrompt = rememberFirstPrompt(key, chatState.cursor?.epoch, transcript, historyEnabled) { fleet.firstPrompt(key, it) }
    val promptRibbon = remember(title, firstPrompt, latestPrompt) { ChatTitle.ribbon(title, firstPrompt, latestPrompt) }
    var showPromptPanel by remember(key) { mutableStateOf(false) }
    LaunchedEffect(promptRibbon == null, hideSessionRibbon) {
        if (promptRibbon == null || hideSessionRibbon) showPromptPanel = false
    }
    var topBarHeight by remember { mutableIntStateOf(0) }
    val reduceMotion = rememberReduceMotion()
    fun revealPrompt(index: Int) {
        if (index < 0) return
        scope.launch {
            if (reduceMotion) listState.scrollToItem(index + headerCount) else listState.animateScrollToItem(index + headerCount)
        }
    }
    fun revealLatestPrompt() = revealPrompt(latestPromptIndex)
    // Offered only while its row is loaded; the panel has its words either way.
    val firstPromptIndex = remember(flatItems, promptRibbon) {
        promptRibbon?.first?.let { first -> flatItems.indexOfFirst { it is ChatListItem.Prompt && it.turnId == first.id } } ?: -1
    }

    Box(modifier = Modifier.fillMaxSize()) {
        Column(modifier = Modifier.fillMaxSize().imePadding()) {
            val hasActivityPanel = transcript != null && (transcript.hasActivityPanel || !chatState.rail.isEmpty || meta.workers.isNotEmpty())
            ChatTopBar(
                title = promptRibbon?.title ?: title,
                promptOpen = showPromptPanel.takeIf { promptRibbon != null },
                onTogglePrompt = {
                    keyboard?.hide()
                    showPromptPanel = !showPromptPanel
                },
                answering = transcript?.answering == true,
                running = meta.runningActivities(transcript),
                workspace = workspace,
                onOpenWorkspace = {
                    showPromptPanel = false
                    onOpenWorkspace(WorkspaceKey(key.device, it.id))
                },
                onBack = onBack.takeIf { showBack },
                modifier = Modifier.onSizeChanged { topBarHeight = it.height },
                subtitle = listOfNotNull(
                    "First prompt".takeIf { promptRibbon?.namesFirst == true },
                    ribbonLine?.ifEmpty { null },
                ).joinToString(" · "),
                showTitleRibbon = !hideSessionRibbon && !typing,
                onOpenSession = { showSessionSheet = true }.takeIf { transcript != null && terminal == null },
                role = roles.ribbon(canPick = !chatState.stale && transcript?.readOnly == false) {
                    keyboard?.hide()
                    showRoleSheet = true
                },
                isFavorite = isFavorite,
                onToggleFavorite = ::toggleFavorite.takeIf { favoriteKey != null },
                overflowActions = meta.barActions(
                    showFilter = promptsOnly || flatItems.isNotEmpty() || earlier != null,
                    promptsOnly = promptsOnly,
                    showLiveMachine = showLiveMachine,
                    openTerminal = { onOpenTerm(key, it) },
                    openDevices = { showDevices = true },
                    toggleMachine = { showLiveMachine = !showLiveMachine },
                    toggleFilter = { promptsOnly = !promptsOnly },
                ),
                pinnedActionCount = (if (hasActivityPanel) 1 else 0) + 1,
                belowBar = {
                    meta.origin?.let { parent ->
                        val name = parent.title.ifBlank { parent.agent ?: "Chat" }
                        TextButton(onClick = { onOpenRoute(AgentRoute.Chat(PaneKey(key.device, parent.pane), name)) }) {
                            val prefix = if (item?.chat?.creator != null) "Created by" else "Coordinator"
                            Text("$prefix · $name", maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
                        }
                    }
                    meta.unlistedCreator?.let { UnlistedCreator(it) }
                    workspace?.let {
                        org.sheprd.remote.ui.github.LinkedIssue(fleet, key.device, it, onOpenIssue)
                    }
                },
                actions = {
                    if (hasActivityPanel) {
                        IconButton(onClick = { showActivityPanel = true }) {
                            Icon(Icons.Default.Layers, contentDescription = "Agent activity panel")
                        }
                    }
                    ContextRing(
                        percent = transcript?.usage?.percent,
                        enabled = transcript != null,
                        onClick = { showSessionSheet = true },
                    )
                },
            )

            ChatRefreshIndicator(meta.link, chatState.refreshing, chatState.problem.takeIf { transcript != null })

            // Live VM session preview card (zero frames fetched while collapsed)
            if (showLiveMachine && !showDevices && activeMachine != null) {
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
                        val summary = item?.chat?.summary
                        val preview = listOfNotNull(summary?.firstPrompt, summary?.lastText)
                            .filter { it.isNotBlank() && it != title }.distinct()
                        LazyColumn(contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            items(preview) { Text(it, style = MaterialTheme.typography.bodyLarge) }
                        }
                    }

                    else -> {
                        LazyColumn(
                            state = listState,
                            modifier = Modifier.fillMaxSize().keepsEnd(listState).nestedScroll(ribbonScrollConnection),
                            contentPadding = PaddingValues(16.dp),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            if (header != null) {
                                item(key = "chat-history", contentType = "history") {
                                    header.Header(enabled = historyEnabled, promptsOnly = promptsOnly)
                                }
                            }
                            if (flatItems.isEmpty() && transcript.entries.isEmpty() && transcript.permissions.isEmpty() && transcript.queued.isEmpty()) {
                                item(key = "chat-empty", contentType = "empty") {
                                    EmptyChat()
                                }
                            }
                            items(flatItems, key = { it.key }, contentType = { it.contentType }) { row ->
                                when (row) {
                                    is ChatListItem.Prompt -> Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                                        row.role?.takeIf { it.switched }?.let { RoleSwitchLine(it) }
                                        val session = transcript.session?.id
                                        val onFork: (() -> Unit)? = if (row.guest || transcript.readOnly || session == null || workspace == null) {
                                            null
                                        } else {
                                            { fork(promptFork(key.pane, session, row.turnId)) }
                                        }
                                        val onEdit: (() -> Unit)? = if (onFork != null && session != null && transcript.brief(row.turnId) == null) {
                                            { fork(org.sheprd.model.ContinueRequest("edit_prompt", pane = key.pane, session = session, through = row.turnId)) }
                                        } else null
                                        ChatPrompt(row.text, onFork = onFork, onEdit = onEdit)
                                        row.role?.role?.takeIf { row.answered }?.let { RoleByline(it, transcript.agent) }
                                    }

                                    is ChatListItem.Update -> ChatPrompt(row.text, line = row.line, onRun = { show ->
                                        openedRuns.value = if (show) openedRuns.value + row.turnId else openedRuns.value - row.line.run
                                    })

                                    is ChatListItem.Tools -> ToolStepsCard(row.tools)

                                    is ChatListItem.MarkdownRow -> ResponseActions(
                                        row.point, key, transcript, false, ::fork,
                                    ) {
                                        if (row.video != null) {
                                            PlayChatVideo(row.video, row.entry, fleet, key, chatState.cursor?.epoch, openChatLink)
                                        } else {
                                            MarkdownBlockItem(row.block, openChatLink, ComponentKey(key, row.id), settling = transcript.answering)
                                        }
                                    }

                                    is ChatListItem.BubbleRow -> BubbleEffectView(row.effect, row.blocks, openChatLink)

                                    is ChatListItem.ButtonRow -> ActionButtonRow(row.buttons, openChatLink)

                                    is ChatListItem.InteractionRow -> AgentInteractionCard(
                                        interaction = row.interaction,
                                        onQuickReply = { reply -> scope.launch { fleet.sendChatCommand(key, ChatCommand.Prompt(reply)) } },
                                        secretCard = { secret ->
                                            SecretRequestCard(fleet, key, row.id, row.interaction, secret, activity, settings.requireBiometricLock)
                                        },
                                    )

                                    is ChatListItem.ReplayEffectRow -> {
                                        TextButton(onClick = { activeScreenEffect = row.effect }) {
                                            Icon(Icons.Default.Replay, contentDescription = null, modifier = Modifier.size(14.dp))
                                            Spacer(Modifier.width(4.dp))
                                            Text("Replay ${row.effect.label}", style = MaterialTheme.typography.labelSmall)
                                        }
                                    }

                                    is ChatListItem.PictureRow -> ChatPictureRow(row.picture) {
                                        openedPicture = row.picture.entryId
                                    }

                                    is ChatListItem.NoticeRow -> ChatNotice(row.text)

                                    is ChatListItem.TurnFooter -> {
                                        if (review != null && row.summary.end == org.sheprd.model.TurnEnd.DONE) {
                                            TurnReviewCard(
                                                row,
                                                displayed,
                                                open = { review.open(row.turnId, displayed) },
                                            ) { completion ->
                                                ResponseActions(row.point, key, transcript, true, ::fork, completion)
                                            }
                                        } else {
                                            ResponseActions(row.point, key, transcript, true, ::fork) {
                                                TurnCompletion(row.summary, row.steps)
                                            }
                                        }
                                    }
                                }
                            }

                            // Waiting permissions at bottom of document
                            if (!chatState.stale && transcript.permissions.isNotEmpty() && item != null) {
                                items(transcript.permissions, key = { "perm:${it.id}" }, contentType = { "perm" }) { perm ->
                                    AnswerCard(
                                        item = item,
                                        question = perm,
                                        activity = activity,
                                        onOpenChat = {},
                                        onAnswer = { opt -> fleet.sendChatCommand(key, ChatCommand.Answer(perm.id, opt.id)) },
                                        fileFleet = fleet,
                                        onAnswerQuestion = { answers -> fleet.sendChatCommand(key, ChatCommand.AnswerQuestion(perm.id, answers)) },
                                    )
                                }
                            }

                            items(askedSecrets, key = { "secret:${it.id}" }, contentType = { "secret" }) { secret ->
                                val asked = meta.secrets.any { it.id == secret.id }
                                CommandSecretCard(fleet, key, secret, activity, settings.requireBiometricLock, asked)
                            }

                            if (item?.chat?.summary?.inbox != null) {
                                item(key = "inbox-recovery") { InboxRecovery(fleet, item) }
                            }

                            // Queued / steered prompts, each as the person's prompt not yet sent
                            items(transcript.queued, key = { "queued:${it.id}" }, contentType = { "queued" }) { q ->
                                QueuedPromptRow(
                                    queued = q,
                                    showActions = !chatState.stale,
                                    onEdit = if (online && !transcript.readOnly && queuedEdit == null && meta.pin != null) {
                                        { queuedEdit = MessageEdit(q.text, emptyList(), q, meta.pin) }
                                    } else null,
                                    onSendNow = { scope.launch { fleet.sendChatCommand(key, ChatCommand.SendNow(q.id)) } },
                                    onRemove = { scope.launch { fleet.sendChatCommand(key, ChatCommand.Unqueue(q.id)) } },
                                )
                            }
                        }
                    }
                }
                PinnedPromptBanner(
                    prompt = stickyPrompt,
                    visible = !promptsOnly && !showPromptPanel && !typing,
                    onReveal = { revealPrompt(it.index) },
                    modifier = Modifier.align(Alignment.TopCenter),
                    resetKey = key,
                )
                if (transcript != null) {
                    JumpToLatestFab(
                        listState = listState,
                        modifier = Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = 8.dp),
                    )
                }
            }

            fun dismissNext(entry: Long) =
                NextStepDismissals.dismiss(key, entry, liveSteps?.hints.orEmpty().map { it.key }.toSet())

            fun sendNext(step: NextSuggestion, entry: Long) {
                if (settings.haptics) {
                    view.performHapticFeedback(
                        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) HapticFeedbackConstants.CONFIRM
                        else HapticFeedbackConstants.VIRTUAL_KEY,
                    )
                }
                step.run?.takeIf { transcript?.runsCommands == true }?.let { line ->
                    fleet.runCommand(key, line)
                    dismissNext(entry)
                    return
                }
                // A shortcut counts as used, as when picked in the composer.
                step.shortcut?.let { id ->
                    scope.launch {
                        fleet.repository.updateSettings { s ->
                            s.copy(shortcuts = s.shortcuts.recordingUse(id, System.currentTimeMillis()))
                        }
                    }
                }
                submit(step.text, emptyList()) { dismissNext(entry) }
            }

            // What the chat offers whether or not its card was dismissed, to find again under +.
            val offeredNow = remember(transcript, liveSteps, settings.shortcuts) {
                ComposerChoice.current(transcript, liveSteps, settings.shortcuts)
            }
            val canSendShortcut = !sending && !dictation.active && transcript != null &&
                (!transcript.readOnly || terminal != null)
            val browse = composerActions(
                fleet, settings, transcript, draft, picker.takeIf { contextScope != null && !sending },
                full = pickedImages.size >= MAX_CHAT_PICTURES || pasting || sending,
                hasAttachments = pickedImages.isNotEmpty() || contexts.isNotEmpty() || pasting,
                onPhotos = { photoPicker.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)) },
                onCapture = { uri ->
                    pickedImages = withPictures(pickedImages, listOf(uri))
                    if (uri !in pickedImages) ClipboardPictures.discard(context, listOf(uri))
                },
                onPaste = ::pastePhotos,
                onSession = { showSessionSheet = true },
                onSendShortcut = if (!canSendShortcut) null else { text ->
                    draft = text
                    submit(text, emptyList()) { draft = draft.removePrefix(text) }
                },
                suggestions = transcript?.takeUnless { it.readOnly }?.let { chat ->
                    SuggestionActions(
                        rows = { ComposerChoice.suggestions(chat, liveSteps, settings.shortcuts, history?.entries.orEmpty()) },
                        offered = offeredNow?.let { NextSuggestion.resolve(it.suggestions, settings.shortcuts) }.orEmpty(),
                        send = { step -> offeredNow?.let { sendNext(step, it.entry) } },
                    )
                },
                onTimer = { showTimerSheet = true }.takeIf { terminal == null && !chatState.stale },
                onText = { text, focus ->
                    dictation.cancel()
                    draft = text
                    if (focus) composerFocus.requestFocus()
                },
            )

            if (sendError != null) {
                Text(sendError!!, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.labelSmall, modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
            }

            transcript?.auth?.takeUnless { chatState.stale }?.let { authPrompt ->
                AgentAuthCard(
                    auth = authPrompt,
                    onCommand = { cmd ->
                        scope.launch { fleet.sendChatCommand(key, cmd) }
                    },
                )
            }

            ChatLinkBanner(meta.link, meta.computerName.ifBlank { "this computer" }) {
                fleet.retry(listOf(key.device))
            }
            if (transcript?.readOnly == true && terminal == null && key.pane.startsWith("core:")) {
                MoveNotice { showMove = true }
            } else
            // Composer bar: on the chat's own background, like iOS, so only the
            // message card stands out rather than a tinted band down to the edge.
            Surface(
                color = Color.Transparent,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
                    if (meta.pin != null) {
                        OutboxPanel(fleet, key, waiting, chatState, online, meta.hostName ?: meta.computerName, recent)
                    }
                    queuedEdit?.takeIf { it.folded }?.let { edit ->
                        androidx.compose.material3.TextButton(onClick = { edit.folded = false }) {
                            Text("Review unsent edit · This chat only")
                        }
                    }
                    if (sending) Text("Preparing message…", style = MaterialTheme.typography.labelSmall)
                    // A stop can leave the keyboard open. Keep Edit prompt reachable.
                    val nextCard = nextStep?.takeIf {
                        !sending && nextSuggestions.isNotEmpty() && (!typing || adding != null || it.stoppedPrompt != null)
                    }?.let { NextCard(it, nextSuggestions, adding != null) }
                    // Only while a limit is set: without one, the bar is as it was.
                    ComposerReveal(timer.limit.takeIf { terminal == null }) { limit ->
                        RunningLine(
                            working = if (chatState.stale || transcript?.status != TranscriptStatus.Working) null
                            else RunningWork(transcript.runningTool?.title, transcript.turn?.startedMs),
                            limit = limit,
                            onAction = if (chatState.stale || transcript?.readOnly != false) null else { action ->
                                when (action) {
                                    TimerAction.EXTEND -> timer.extend()
                                    TimerAction.PICK -> showTimerSheet = true
                                    TimerAction.OFF -> timer.set(null)
                                }
                            },
                        )
                    }
                    ComposerReveal(nextCard) { card ->
                        val shownNext = card.offer
                        NextStepSuggestions(
                            suggestions = card.suggestions,
                            adding = card.adding,
                            runs = transcript?.runsCommands == true,
                            onSend = { step ->
                                if (draft.isNotBlank() || sending) return@NextStepSuggestions
                                sendNext(step, shownNext.entry)
                            },
                            onEdit = { choices ->
                                val unchanged = adding?.let { it.text == draft } ?: draft.isBlank()
                                if (sending || !unchanged) return@NextStepSuggestions
                                val combined = (adding ?: NextStep.Draft(shownNext.entry)).add(choices, liveSteps)
                                nextDraft = combined
                                draft = combined.text
                                composerFocus.requestFocus()
                                keyboard?.show()
                            },
                            onEditPrompt = shownNext.stoppedPrompt?.takeIf { draft.isEmpty() }?.let { text ->
                                {
                                    if (!sending && draft.isEmpty() && shownNext == nextStep && textOnly && !dictation.active) {
                                        dismissNext(shownNext.entry)
                                        nextDraft = null
                                        draft = text
                                        composerFocus.requestFocus()
                                        keyboard?.show()
                                    }
                                }
                            },
                            onDismiss = { dismissNext(shownNext.entry) },
                            modifier = Modifier.padding(bottom = 8.dp),
                        )
                    }
                    credit?.suggestion?.takeIf { !composerEmpty && !sending && transcript?.answering != true }?.let { suggestion ->
                        ChatCreditSuggestion(suggestion, onUse = {
                            if (settings.haptics) view.performHapticFeedback(HapticFeedbackConstants.KEYBOARD_TAP)
                            creditFeed.took()
                            scope.launch { fleet.sendChatCommand(key, suggestion.command)?.let { sendError = it } }
                        }, modifier = Modifier.padding(bottom = 4.dp))
                    }
                    if (contextScope != null) ContextPanel(contextScope, picker, sending, onOpenRoute, onOpenPullRequest)
                    else if (contexts.isNotEmpty()) Text("Reconnect to this chat to inspect context.")
                    ChatComposer(
                        edge = roles.role?.fill,
                        context = picker.takeIf { contextScope != null && !sending },
                        draft = draft,
                        onDraftChange = { next ->
                            // Typing takes over from the voice, which would overwrite it.
                            dictation.cancel()
                            nextDraft = null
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
                        placeholder = when {
                            dictation.active -> "Listening…"
                            transcript?.readOnly == true -> "Send to terminal"
                            else -> "Message ${transcript?.agent ?: "agent"}"
                        },
                        images = pickedImages,
                        pasting = pasting,
                        action = composerAction(answering = !chatState.stale && transcript?.answering == true, empty = composerEmpty, dictation = dictation.phase),
                        canSend = !sending && !pasting && !composerEmpty,
                        onAttach = browse,
                        onRemoveImage = { uri ->
                            pickedImages = pickedImages - uri
                            // A send under way may still be reading it; it discards it itself.
                            if (!sending) ClipboardPictures.discard(context, listOf(uri))
                        },
                        onAction = {
                            when (composerAction(!chatState.stale && transcript?.answering == true, composerEmpty, dictation.phase)) {
                                ComposerAction.DICTATE -> {
                                    sendError = null
                                    dictate()
                                }
                                ComposerAction.STOP_DICTATING -> dictation.finish()
                                ComposerAction.FINISH_DICTATING -> Unit
                                ComposerAction.STOP -> scope.launch { fleet.sendChatCommand(key, ChatCommand.Cancel) }
                                ComposerAction.SEND -> {
                                    // Clears only what was sent: words and pictures added meanwhile stay.
                                    val sentDraft = draft
                                    val sentImages = pickedImages
                                    submit(if (contexts.isEmpty()) sentDraft.trim() else sentDraft, sentImages, includeContext = contexts.isNotEmpty(), typed = true) {
                                        if (contexts.isNotEmpty()) ChatDrafts.update(key) { it.copy(context = it.context - contexts.toSet()) }
                                        // Attachments can hide the card before submission.
                                        if (adding != null) {
                                            NextStepDismissals.dismiss(key, adding.entry, adding.hintKeys)
                                        }
                                        nextDraft = null
                                        draft = draft.removePrefix(sentDraft)
                                        pickedImages = pickedImages - sentImages.toSet()
                                    }
                                }
                            }
                        },
                        focusRequester = composerFocus,
                        modifier = Modifier.onFocusChanged { composerFocused = it.hasFocus },
                    )
                    ComposerReveal(credit?.takeUnless { typing }) { ChatCreditLine(it, Modifier.padding(top = 4.dp)) }
                }
            }
        }

        PromptPanelOverlay(
            open = showPromptPanel && promptRibbon != null,
            onClose = { showPromptPanel = false },
            modifier = Modifier.padding(top = with(LocalDensity.current) { topBarHeight.toDp() }),
        ) {
            PromptPanel(
                prompt = promptRibbon?.latest?.text.orEmpty(),
                first = promptRibbon?.first?.text,
                onRevealFirst = {
                    showPromptPanel = false
                    revealPrompt(firstPromptIndex)
                }.takeIf { firstPromptIndex >= 0 },
                session = ribbonLine.orEmpty(),
                favorite = isFavorite,
                onReveal = {
                    showPromptPanel = false
                    revealLatestPrompt()
                },
                onSession = {
                    showPromptPanel = false
                    showSessionSheet = true
                }.takeIf { terminal == null },
                onFavorite = ::toggleFavorite.takeIf { favoriteKey != null },
            )
        }

        ScreenEffectOverlay(effect = activeScreenEffect, onFinished = { activeScreenEffect = null })
    }

    continuation?.let { destination ->
        ChatContinuations(
            fleet, destination,
            onPending = { continuation = destination.copy(pending = it) },
            onDismiss = { continuation = null },
        ) { target, title -> if (target != key) onOpenRoute(AgentRoute.Chat(target, title)) }
    }
    if (showMove && transcript != null) {
        ContinueChatSheet(fleet, key, transcript, sending, { showMove = false }, onOpenRoute)
    }
    if (showTimerSheet) {
        TimeLimitSheet(timer.limit?.reached == false, onStart = timer::set, onDismiss = { showTimerSheet = false })
    }
    if (showRoleSheet && roles.offered) {
        RoleSheet(
            current = roles.role,
            enabled = settings.agentRoles,
            load = { fleet.roles(key.device) },
            onPick = roles::pick,
            onDismiss = { showRoleSheet = false },
        )
    }
    if (showSessionSheet && transcript != null) {
        SessionSettingsSheet(
            transcript = transcript,
            hostName = meta.hostName,
            backend = meta.item?.chat?.backendName,
            canFavorite = favoriteKey != null,
            isFavorite = isFavorite,
            onToggleFavorite = { toggleFavorite() },
            inbox = meta.item?.chat?.summary?.inbox,
            updatePush = { edit ->
                val (client, token) = fleet.sessionFor(key.device)
                client.editInbox(key.pane, edit, token)
            },
            onDismiss = { showSessionSheet = false },
            role = if (roles.offered && !chatState.stale) {
                SessionRole(roles.role) { showSessionSheet = false; showRoleSheet = true }
            } else null,
            onCopyLink = meta.item?.let { selected ->
                { context.copyChatLink(fleet.state.value.sessionReference(selected, chatFlow.value, expectedThread)) }
            },
            onHistory = workspace?.let { ws ->
                {
                    showSessionSheet = false
                    continuation = ContinuationDestination(WorkspaceKey(key.device, ws.id), key.pane)
                }
            },
            onMove = if (key.pane.startsWith("core:")) {
                { showSessionSheet = false; showMove = true }
            } else null,
            onCommand = { cmd -> scope.launch { fleet.sendChatCommand(key, cmd) } },
            nextAgent = nextAgents[key]?.waiting(transcript),
            onPickAgent = { agent -> fleet.agentPicks.pick(key, agent, transcript) },
            credit = credit?.takeUnless { transcript.readOnly },
        )
    }

    fun addToDraft(text: String) {
        dictation.cancel()
        draft = if (draft.isBlank()) text else "${draft.trimEnd()}\n\n$text"
    }
    if (showActivityPanel && transcript != null) {
        ChatActivityPanel(
            fleet = fleet,
            key = key,
            transcript = transcript,
            rail = chatState.rail,
            branch = workspace?.pullRequest,
            scope = scope,
            onDismiss = { showActivityPanel = false },
            workers = meta.workers,
            onOpenWorker = { onOpenRoute(AgentRoute.Chat(PaneKey(key.device, it.pane), RowText.title(it))) },
            onWatch = onWatch,
            onOpenPullRequest = onOpenPullRequest,
            onOpenLink = { openWebLink(context, it, settings.linkOpening) },
            onDraft = if (transcript.readOnly) null else { text ->
                addToDraft(text)
                composerFocus.requestFocus()
            },
            onSend = if (transcript.readOnly) null else { text ->
                // One that is not sent goes to the composer, with the reason.
                if (sending) {
                    sendError = "Wait for the last message to send, then try again."
                    addToDraft(text)
                } else submit(text, emptyList(), onFailed = { addToDraft(text) }) {}
            },
            onProblem = { error -> if (!showActivityPanel) sendError = error },
        )
    }

    openedPicture?.let { entryId ->
        val pictures = remember(flatItems) { chatPictures(flatItems) }
        ChatPictureViewer(pictures, entryId, onDismiss = { openedPicture = null })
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
