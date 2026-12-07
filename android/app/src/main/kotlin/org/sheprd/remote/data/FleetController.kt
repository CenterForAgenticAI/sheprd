package org.sheprd.remote.data

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import androidx.compose.runtime.Immutable
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancelChildren
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharingStarted
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.stateIn
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.sheprd.fleetlog.FleetApiHost
import org.sheprd.fleetlog.FleetStatus
import org.sheprd.fleetlog.HostLink
import org.sheprd.github.ComputerWorkspaces
import org.sheprd.github.GitHubClient
import org.sheprd.github.IssueDemoData
import org.sheprd.github.IssueDetail
import org.sheprd.github.IssueFilter
import org.sheprd.github.IssueLists
import org.sheprd.github.PullRequestDetail
import org.sheprd.github.PullRequestLists
import org.sheprd.github.ReactionContent
import org.sheprd.github.ReactionGroup
import org.sheprd.model.ApiModels
import org.sheprd.model.ChangeList
import org.sheprd.model.ChangeScope
import org.sheprd.model.ChatCommand
import org.sheprd.model.ChatItem
import org.sheprd.model.ChatSnapshot
import org.sheprd.model.Computer
import org.sheprd.model.Cursor
import org.sheprd.model.CursorChange
import org.sheprd.model.DemoData
import org.sheprd.model.FileDiff
import org.sheprd.model.Home
import org.sheprd.model.LiveEvent
import org.sheprd.model.LiveHome
import org.sheprd.model.LiveRequest
import org.sheprd.model.LiveView
import org.sheprd.model.NewChatRequest
import org.sheprd.model.NewOptions
import org.sheprd.model.NewProjectRequest
import org.sheprd.model.NewSources
import org.sheprd.model.NewWorkspaceRequest
import org.sheprd.model.PairingLink
import org.sheprd.model.PaneKey
import org.sheprd.model.PullRequestChecks
import org.sheprd.model.SheprdJson
import org.sheprd.model.TermAction
import org.sheprd.model.TermPrompt
import org.sheprd.model.TermScreen
import org.sheprd.model.TermSize
import org.sheprd.model.TerminalItem
import org.sheprd.model.Transcript
import org.sheprd.model.applyChange
import org.sheprd.nearby.NearbyComputer
import org.sheprd.remote.net.DeviceKey
import org.sheprd.remote.net.NearbyDiscovery
import org.sheprd.remote.net.RelayManager
import org.sheprd.remote.net.RemoteClient
import org.sheprd.remote.net.UnauthorizedDeviceException
import org.sheprd.remote.push.PushCoordinator
import org.sheprd.remote.system.NeedsYouWidget
import org.sheprd.remote.system.SheprdNotifications
import org.sheprd.voice.VoiceCatalog
import java.util.concurrent.ConcurrentHashMap

enum class MachineLinkState {
    ONLINE,
    CONNECTING,
    OFFLINE,
    REVOKED,
    OUTDATED,
}

@Immutable
data class MachineState(
    val computer: Computer,
    val status: MachineLinkState = MachineLinkState.CONNECTING,
    val activeOrigin: String? = null,
    val home: Home? = null,
    val diagnostic: String? = null,
) {
    val presentedStatus: MachineLinkState
        get() = if (home?.needsUpdate == true) MachineLinkState.OUTDATED else status
}

@Immutable
data class ChatViewState(
    val key: PaneKey,
    val transcript: Transcript? = null,
    val cursor: Cursor? = null,
    val connected: Boolean = false,
    val problem: String? = null,
)

@Immutable
data class TermViewState(
    val key: PaneKey,
    val screen: TermScreen? = null,
    val size: TermSize? = null,
    val problem: String? = null,
)

sealed class PairingState {
    data object Idle : PairingState()
    data class Claiming(val origin: String) : PairingState()
    data class WaitingApproval(val computerName: String, val code: String) : PairingState()
    data class Paired(val computer: Computer) : PairingState()
    data class Failed(val message: String) : PairingState()
}

@Immutable
data class FleetUiState(
    val machines: List<MachineState> = emptyList(),
    val demoMode: Boolean = false,
    val syncing: Boolean = false,
    val notice: String? = null,
    val fleetStatus: FleetStatus = FleetStatus(),
    val hostLinksByDevice: Map<String, List<HostLink>> = emptyMap(),
    val postingHosts: Set<String> = emptySet(),
    val pullRequests: PullRequestLists? = null,
    val pullRequestsLoading: Boolean = false,
    val pullRequestsError: String? = null,
    val issues: IssueLists? = null,
    val issuesLoading: Boolean = false,
    val issuesError: String? = null,
) {
    val hasComputers: Boolean get() = machines.isNotEmpty()
    val waitingCount: Int by lazy(LazyThreadSafetyMode.NONE) {
        machines.sumOf { it.home?.waiting ?: 0 }
    }

    val chatItems: List<ChatItem> by lazy(LazyThreadSafetyMode.NONE) {
        machines.flatMap { m ->
            m.home?.workspaces.orEmpty().flatMap { ws ->
                ws.chats.map { ChatItem(m.computer, ws, it) }
            }
        }
    }

    val terminalItems: List<TerminalItem> by lazy(LazyThreadSafetyMode.NONE) {
        machines.flatMap { m ->
            m.home?.workspaces.orEmpty().flatMap { ws ->
                ws.terminals.map { TerminalItem(m.computer, ws, it) }
            }
        }
    }

    val agentTerminals: List<TerminalItem> by lazy(LazyThreadSafetyMode.NONE) {
        terminalItems.filter { it.agent != null }
    }

    fun computerWorkspaces(): List<ComputerWorkspaces> =
        machines.map { m ->
            ComputerWorkspaces(
                device = m.computer.device,
                computer = m.computer.name,
                workspaces = m.home?.workspaces.orEmpty(),
            )
        }

    fun gitHubRepositories(host: String = "github.com"): List<String> =
        machines.flatMap { m ->
            m.home?.workspaces.orEmpty().mapNotNull { ws ->
                val gh = ws.github ?: return@mapNotNull null
                if (!gh.host.equals(host, ignoreCase = true)) return@mapNotNull null
                gh.fullName
            }
        }

    fun voiceCatalog(): VoiceCatalog = VoiceCatalog(
        computers = machines.map { VoiceCatalog.Host(it.computer.device, it.computer.name) },
        chats = chatItems.map { VoiceCatalog.Chat(it.key, it.chat.title, it.computer.name, it.question != null) },
        repositories = machines.flatMap { m ->
            m.home?.workspaces.orEmpty().map { ws ->
                VoiceCatalog.Repo(m.computer.device, ws.worktree?.label ?: ws.label, ws.cwd)
            }
        },
    )
}

/**
 * Multi-computer connection coordinator (`Fleet` + `ComputerLink` + `DemoFleet` + `GitHubDirect`):
 * - Opens instantly from cached homes on disk
 * - Races saved origins per computer with capped exponential backoff
 * - Maintains one authenticated `/api/v2/live` WebSocket per computer
 * - Coalesces latest UI state via [StateFlow] and pushes updates to Glance Widget & Live Progress notifications.
 */
class FleetController(
    private val context: Context,
    val repository: AppRepository,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    val nearby = NearbyDiscovery(context)
    val github = GitHubClient()
    val push = PushCoordinator(context)
    val relayManager = RelayManager(context)

    val settings: StateFlow<UserSettings> = repository.settingsFlow
        .stateIn(scope, SharingStarted.Eagerly, UserSettings())

    private val _state = MutableStateFlow(FleetUiState())
    val state: StateFlow<FleetUiState> = _state.asStateFlow()

    private val pairingCoordinator = PairingCoordinator(
        scope = scope,
        nearby = nearby,
        relayManager = relayManager,
        onPaired = { addComputer(it) },
    )
    val pairing: StateFlow<PairingState> = pairingCoordinator.state

    private val fleetMembership = FleetMembershipCoordinator(
        context = context,
        scope = scope,
        relayManager = relayManager,
        computersProvider = { _state.value.machines.map { it.computer } },
        sessionProvider = { device -> sessionFor(device) },
        onComputerLinked = { addComputer(it) },
        onUpdateComputer = { device, transform -> updateComputer(device, transform) },
    )

    private val hostLinks = HostLinksCoordinator(
        scope = scope,
        computersProvider = { _state.value.machines.map { it.computer } },
        sessionProvider = { device -> sessionFor(device) },
        onHostPaired = { addComputer(it) },
    )

    val githubAuth: GitHubCoordinator = GitHubCoordinator(
        scope = scope,
        repository = repository,
        settings = settings,
        sessionFor = { device -> sessionFor(device) },
        invalidateSession = { device -> cachedSessions.remove(device) },
        onCredentialsChanged = {
            if (settings.value.githubToken.isBlank()) {
                _state.update {
                    it.copy(
                        pullRequests = null,
                        pullRequestsError = null,
                        issues = null,
                        issuesError = null,
                    )
                }
            }
            refreshPullRequests()
            refreshIssues()
        },
    )

    private val chats = ConcurrentHashMap<PaneKey, MutableStateFlow<ChatViewState>>()
    private val pendingChatChanges = ConcurrentHashMap<PaneKey, MutableList<CursorChange>>()
    private val chatFlushJobs = ConcurrentHashMap<PaneKey, Job>()
    private val terms = ConcurrentHashMap<PaneKey, MutableStateFlow<TermViewState>>()
    private val activeLinks = ConcurrentHashMap<String, LinkRunner>()
    private val cachedSessions = ConcurrentHashMap<String, Pair<RemoteClient, String>>()
    private val subscribedViews = ConcurrentHashMap<String, MutableSet<LiveView>>()
    @Volatile private var cacheSaveJob: Job? = null
    @Volatile private var surfaceSyncJob: Job? = null
    @Volatile private var lastSurfaceSignature: String? = null
    @Volatile private var prRefreshJob: Job? = null
    @Volatile private var issueRefreshJob: Job? = null

    init {
        val saved = repository.loadComputers()
        val cachedHomes = repository.loadCachedHomes()
        if (saved.isNotEmpty()) {
            _state.update {
                it.copy(
                    machines = saved.map { pc ->
                        MachineState(computer = pc, status = MachineLinkState.CONNECTING, home = cachedHomes[pc.device])
                    },
                )
            }
            saved.forEach { startLink(it) }
        }
        scope.launch {
            fleetMembership.status.collect { st ->
                _state.update { it.copy(fleetStatus = st) }
            }
        }
        scope.launch {
            hostLinks.rowsByDevice.collect { rows ->
                _state.update { it.copy(hostLinksByDevice = rows) }
            }
        }
        scope.launch {
            hostLinks.posting.collect { posting ->
                _state.update { it.copy(postingHosts = posting) }
            }
        }
        fleetMembership.onComputersChanged()
        push.refreshFcmTokenIfAvailable { onFcmTokenRefreshed(it) }
        registerNetworkMonitor()
    }

    private fun registerNetworkMonitor() {
        val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
        runCatching {
            cm.registerDefaultNetworkCallback(
                object : ConnectivityManager.NetworkCallback() {
                    override fun onAvailable(network: Network) {
                        reconnectOffline(includeStalledConnecting = false)
                    }
                },
            )
        }
    }

    /** Called when the activity returns to the foreground; wakes stalled/offline links immediately. */
    fun onForeground() {
        reconnectOffline(includeStalledConnecting = true)
    }

    private fun reconnectOffline(includeStalledConnecting: Boolean) {
        if (_state.value.demoMode) return
        val now = android.os.SystemClock.elapsedRealtime()
        _state.value.machines.forEach { m ->
            val runner = activeLinks[m.computer.device]
            val shouldReconnect = when (m.status) {
                MachineLinkState.OFFLINE -> true
                MachineLinkState.CONNECTING -> includeStalledConnecting && (runner == null || runner.isStalled(now))
                else -> false
            }
            if (shouldReconnect) {
                runner?.reconnectNow() ?: startLink(m.computer)
            }
        }
    }

    fun startDemo() {
        stopAllLinks()
        val demoMachines = DemoData.computers.map { pc ->
            MachineState(
                computer = pc,
                status = MachineLinkState.ONLINE,
                activeOrigin = DemoData.ORIGIN,
                home = DemoData.home(pc.device),
            )
        }
        _state.update {
            it.copy(
                machines = demoMachines,
                demoMode = true,
                pullRequests = GitHubClient.demoLists,
                issues = IssueDemoData.demoLists,
            )
        }
        syncSystemSurfaces()
    }

    fun exitDemo() {
        val saved = repository.loadComputers()
        _state.update {
            it.copy(
                demoMode = false,
                machines = saved.map { pc -> MachineState(pc, MachineLinkState.CONNECTING) },
                pullRequests = null,
                issues = null,
            )
        }
        saved.forEach { startLink(it) }
        syncSystemSurfaces()
    }

    fun clearNotice() {
        _state.update { it.copy(notice = null) }
    }

    fun resetPairing() {
        pairingCoordinator.reset()
    }

    fun pairWithLink(rawLink: String) {
        pairingCoordinator.pairWithLink(rawLink)
    }

    fun pairWithNearby(computer: NearbyComputer) {
        pairingCoordinator.pairWithNearby(computer)
    }

    fun addComputer(computer: Computer) {
        if (_state.value.demoMode) exitDemo()
        val existing = repository.loadComputers()
        // Never overwrite a directly paired computer with a vouched/fleet-linked copy of the same host.
        if (computer.via != null && existing.any { it.fingerprint == computer.fingerprint && it.via == null }) {
            fleetMembership.onComputersChanged()
            hostLinks.onComputersChanged()
            return
        }
        val replaced = existing.filter {
            it.device == computer.device || (it.fingerprint == computer.fingerprint && it.via != null)
        }
        replaced.forEach { old ->
            if (old.device != computer.device) {
                activeLinks.remove(old.device)?.stop()
                cachedSessions.remove(old.device)
            }
        }
        val updated = existing.filterNot { old -> replaced.any { it.device == old.device } } + computer
        repository.saveComputers(updated)
        _state.update { st ->
            st.copy(
                machines = st.machines.filterNot { m -> replaced.any { it.device == m.computer.device } } +
                    MachineState(computer),
            )
        }
        startLink(computer)
        fleetMembership.onComputersChanged()
        hostLinks.onComputersChanged()
    }

    fun forgetComputer(computer: Computer) {
        if (DemoData.owns(computer.device)) {
            exitDemo()
            return
        }
        activeLinks.remove(computer.device)?.stop()
        cachedSessions.remove(computer.device)
        DeviceKey.delete(computer)
        push.onComputerRemoved(computer.device)
        relayManager.removeComputer(computer.device)
        hostLinks.forget(computer)
        val remaining = repository.loadComputers().filterNot { it.device == computer.device }
        repository.saveComputers(remaining)
        _state.update { st -> st.copy(machines = st.machines.filterNot { it.computer.device == computer.device }) }
        fleetMembership.onComputersChanged()
        hostLinks.onComputersChanged()
        syncSystemSurfaces()
    }

    fun joinFleet() {
        if (_state.value.demoMode) return
        fleetMembership.join()
    }

    fun cancelFleetJoin() {
        if (_state.value.demoMode) return
        fleetMembership.cancelJoin()
    }

    fun linkFleetHosts(hosts: List<FleetApiHost> = emptyList()) {
        if (_state.value.demoMode) return
        fleetMembership.linkHosts(hosts)
    }

    fun refreshFleet() {
        if (_state.value.demoMode) return
        fleetMembership.refresh()
    }

    fun dismissFleetOffer() {
        fleetMembership.dismissOffer()
    }

    fun pairVouchedHost(throughDevice: String, hostId: String) {
        if (_state.value.demoMode) return
        hostLinks.pairHost(throughDevice, hostId)
    }

    fun updateComputer(device: String, transform: (Computer) -> Computer) {
        val current = repository.loadComputers()
        val updated = current.map { if (it.device == device) transform(it) else it }
        repository.saveComputers(updated)
        _state.update { st ->
            st.copy(machines = st.machines.map { m -> if (m.computer.device == device) m.copy(computer = transform(m.computer)) else m })
        }
    }

    fun refreshAll() {
        if (_state.value.demoMode) return
        _state.value.machines.forEach { m ->
            activeLinks[m.computer.device]?.reconnectNow() ?: startLink(m.computer)
            if (m.computer.via == null) hostLinks.onComputerOnline(m.computer, force = true)
        }
        fleetMembership.refresh()
    }

    fun observeChat(key: PaneKey): StateFlow<ChatViewState> {
        val flow = chats.getOrPut(key) { MutableStateFlow(ChatViewState(key)) }
        if (DemoData.owns(key.device)) {
            val transcript = DemoData.transcript(key.pane)
            flow.value = ChatViewState(
                key = key,
                transcript = transcript,
                connected = transcript != null,
                problem = if (transcript == null) "This demo chat has no sample transcript." else null,
            )
            return flow.asStateFlow()
        }
        subscribe(key.device, LiveView.Chat(key.pane))
        val wsOpen = activeLinks[key.device]?.isOpen == true
        scope.launch {
            // When the live WebSocket is already open, it pushes ChatSnapshotEvent immediately.
            // Wait briefly before falling back to HTTP to avoid fetching and decoding a multi-MB
            // snapshot twice on every chat open.
            if (wsOpen) {
                delay(1_200L)
                if (flow.value.transcript != null) return@launch
            }
            runCatching {
                val (client, bearer) = sessionFor(key.device)
                val snap: ChatSnapshot = client.getChat(key.pane, bearer)
                flow.update { cur ->
                    if (cur.transcript != null) cur
                    else cur.copy(transcript = snap.transcript, cursor = snap.cursor, connected = snap.connected, problem = null)
                }
            }.onFailure { err ->
                flow.update { if (it.transcript == null) it.copy(problem = err.message) else it }
            }
        }
        return flow.asStateFlow()
    }

    fun closeChat(key: PaneKey) {
        chatFlushJobs.remove(key)?.cancel()
        pendingChatChanges.remove(key)
        if (!DemoData.owns(key.device)) unsubscribe(key.device, LiveView.Chat(key.pane))
    }

    fun observeTerm(key: PaneKey, size: TermSize? = null): StateFlow<TermViewState> {
        val flow = terms.getOrPut(key) { MutableStateFlow(TermViewState(key, size = size)) }
        if (DemoData.owns(key.device)) {
            val screen = DemoData.screen(key.pane)
            flow.value = TermViewState(key, screen = screen, size = size)
            return flow.asStateFlow()
        }
        subscribe(key.device, LiveView.Term(key.pane), size = size)
        return flow.asStateFlow()
    }

    fun closeTerm(key: PaneKey) {
        if (!DemoData.owns(key.device)) unsubscribe(key.device, LiveView.Term(key.pane))
    }

    fun scrollTerm(key: PaneKey, lines: Int) {
        if (DemoData.owns(key.device)) return
        activeLinks[key.device]?.send(LiveRequest.TermScroll(key.pane, lines))
    }

    suspend fun sendChatCommand(key: PaneKey, command: ChatCommand): String? {
        if (DemoData.owns(key.device)) return "Demo mode — pair a real computer to send commands."
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.sendCommand(command, key.pane, bearer)
        }.getOrElse { it.message ?: "Command failed" }
    }

    suspend fun uploadAndPrompt(key: PaneKey, text: String, images: List<ByteArray>): String? {
        if (DemoData.owns(key.device)) return "Demo mode — pair a real computer to send prompts."
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            val ids = images.map { client.uploadChatImage(it, key.pane, bearer) }
            client.sendCommand(ChatCommand.Prompt(text, ids), key.pane, bearer)
        }.getOrElse { it.message ?: "Could not send prompt" }
    }

    suspend fun sendTermKeys(key: PaneKey, keys: List<String>) {
        if (DemoData.owns(key.device)) return
        runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termKeys(keys, key.pane, bearer)
        }
    }

    suspend fun sendTermPaste(key: PaneKey, text: String) {
        if (DemoData.owns(key.device)) return
        runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termPaste(text, key.pane, bearer)
        }
    }

    suspend fun sendTermAction(key: PaneKey, action: TermAction): String? {
        if (DemoData.owns(key.device)) return null
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termAction(action, key.pane, bearer)
        }.getOrNull()
    }

    suspend fun uploadTermFile(key: PaneKey, bytes: ByteArray, fileName: String? = null) {
        if (DemoData.owns(key.device)) return
        runCatching {
            val (client, bearer) = sessionFor(key.device)
            if (fileName == null) client.termUploadImage(bytes, key.pane, bearer)
            else client.termUploadFile(bytes, fileName, key.pane, bearer)
        }.onFailure { err -> _state.update { it.copy(notice = err.message) } }
    }

    suspend fun loadTermPrompt(key: PaneKey): TermPrompt? {
        if (DemoData.owns(key.device)) return null
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termPrompt(key.pane, bearer)
        }.getOrNull()
    }

    suspend fun chooseTermPrompt(key: PaneKey, prompt: TermPrompt, choice: TermPrompt.Choice, text: String?): String? {
        if (DemoData.owns(key.device)) return "Demo mode"
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.termChoose(choice, prompt, text, key.pane, bearer)
            null
        }.getOrElse { it.message }
    }

    suspend fun convertTerminalToChat(device: String, offer: Home.TerminalRow.ConvertOffer): Result<String?> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.convertToChat(offer, bearer)
        }
    }

    fun setFavorite(key: PaneKey, favorite: Boolean) {
        if (DemoData.owns(key.device)) return
        scope.launch {
            runCatching {
                val (client, bearer) = sessionFor(key.device)
                client.setFavorite(favorite, key.pane, bearer)
            }
        }
    }

    fun setRead(device: String, panes: List<String>, read: Boolean) {
        if (DemoData.owns(device) || panes.isEmpty()) return
        scope.launch {
            runCatching {
                val (client, bearer) = sessionFor(device)
                client.setRead(read, panes, bearer)
            }
        }
    }

    fun summarizeChat(key: PaneKey) {
        if (DemoData.owns(key.device)) return
        scope.launch {
            runCatching {
                val (client, bearer) = sessionFor(key.device)
                client.summarize(key.pane, bearer)
            }.onFailure { err -> _state.update { it.copy(notice = err.message) } }
        }
    }

    suspend fun suggestWorkspaceTitle(key: PaneKey): Result<String> {
        if (DemoData.owns(key.device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(key.device)
            client.suggestTitle(key.pane, bearer)
        }
    }

    suspend fun renameWorkspace(device: String, workspaceId: String, label: String): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.renameWorkspace(workspaceId, label, bearer)
        }
    }

    suspend fun closeWorkspace(device: String, workspaceId: String): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.closeWorkspace(workspaceId, bearer)
        }
    }

    suspend fun removeWorktree(device: String, workspaceId: String, discard: Boolean): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.removeWorktree(workspaceId, discard, bearer)
        }
    }

    suspend fun newOptions(device: String): Result<NewOptions> {
        if (DemoData.owns(device)) {
            return Result.success(
                NewOptions(
                    agents = VoiceCatalog.defaultAgents,
                    recent = listOf("/Users/demo/sheprd"),
                    roots = listOf(NewOptions.Root(path = "/Users/demo", folders = listOf("/Users/demo/sheprd"))),
                ),
            )
        }
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.newOptions(bearer)
        }
    }

    suspend fun newSources(device: String, cwd: String): NewSources? {
        if (DemoData.owns(device)) return NewSources(branches = listOf("main", "feat/chart-legend"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.newSources(cwd, bearer)
        }.getOrNull()
    }

    suspend fun createProject(device: String, req: NewProjectRequest): Result<String> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.createProject(req, bearer)
        }
    }

    suspend fun createWorkspace(device: String, req: NewWorkspaceRequest): Result<PaneKey?> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            val created = client.createWorkspace(req, bearer)
            created.pane?.let { PaneKey(device, it) }
        }
    }

    suspend fun startChat(device: String, workspaceId: String, req: NewChatRequest): Result<PaneKey?> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            val created = client.startChat(req, workspaceId, bearer)
            created.pane?.let { PaneKey(device, it) }
        }
    }

    suspend fun startTerminal(device: String, workspaceId: String): Result<PaneKey> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            PaneKey(device, client.newTerminal(workspaceId, bearer))
        }
    }

    suspend fun loadChanges(device: String, workspaceId: String, scope: ChangeScope): Result<ChangeList> {
        if (DemoData.owns(device)) {
            return Result.success(
                ChangeList(
                    total = 2,
                    base = "main",
                    files = listOf(
                        org.sheprd.model.ChangedFile(path = "app/src/main/kotlin/NeedsYouWidget.kt", status = "modified", added = 48, removed = 12),
                        org.sheprd.model.ChangedFile(path = "app/src/test/kotlin/WidgetTest.kt", status = "added", added = 44, removed = 2),
                    ),
                ),
            )
        }
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.changes(workspaceId, scope, bearer)
        }
    }

    suspend fun loadFileDiff(device: String, workspaceId: String, path: String, scope: ChangeScope): Result<FileDiff> {
        if (DemoData.owns(device)) {
            return Result.success(
                FileDiff(
                    path = path,
                    lines = listOf(
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.HUNK, text = "@@ -12,6 +12,10 @@ class NeedsYouWidget : GlanceAppWidget() {"),
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.CONTEXT, old = 12, new = 12, text = "    override suspend fun provideGlance(context: Context, id: GlanceId) {"),
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.REMOVED, old = 13, text = "        val count = 0"),
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.ADDED, new = 13, text = "        val state = SheprdApp.from(context).fleet.state.value"),
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.ADDED, new = 14, text = "        val count = state.waitingCount"),
                        org.sheprd.model.DiffLine(org.sheprd.model.DiffLine.Kind.CONTEXT, old = 14, new = 15, text = "        provideContent { WidgetBody(count) }"),
                    ),
                ),
            )
        }
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.fileDiff(path, workspaceId, scope, bearer)
        }
    }

    suspend fun loadChecks(device: String, workspaceId: String): PullRequestChecks? {
        if (DemoData.owns(device)) return null
        return runCatching {
            val (client, bearer) = sessionFor(device)
            client.checks(workspaceId, bearer)
        }.getOrNull()
    }

    suspend fun sendFailingCheckLog(device: String, workspaceId: String, job: Long, targetPane: String): Result<Unit> {
        if (DemoData.owns(device)) return Result.failure(IllegalStateException("Demo mode"))
        return runCatching {
            val (client, bearer) = sessionFor(device)
            val excerpt = client.checkLog(job, workspaceId, bearer)
            val prompt = "The CI check `${excerpt.name ?: "job #$job"}` failed. Here is the log excerpt:\n\n```\n${excerpt.excerpt}\n```\n\nPlease investigate and fix it."
            client.sendCommand(ChatCommand.Prompt(prompt), targetPane, bearer)
            Unit
        }
    }

    fun setGitHubSection(section: String) {
        scope.launch {
            repository.updateSettings { it.copy(githubSection = section) }
        }
    }

    private suspend fun resolveGitHubToken(host: String): String =
        githubAuth.resolveToken(host, _state.value.machines)

    private suspend fun <T> withGitHubRetry(host: String, block: suspend (String) -> T): Result<T> {
        val token = resolveGitHubToken(host)
        if (token.isBlank()) return Result.failure(IllegalStateException("NO_GITHUB_TOKEN"))
        val first = runCatching { block(token) }
        val err = first.exceptionOrNull() ?: return first
        if (settings.value.githubToken.isBlank() && err.message?.contains("(401)") == true) {
            githubAuth.evictLease(host)
            val refreshed = resolveGitHubToken(host)
            if (refreshed.isNotBlank()) return runCatching { block(refreshed) }
        }
        return first
    }

    fun refreshPullRequests(force: Boolean = true) {
        if (_state.value.demoMode) {
            _state.update { it.copy(pullRequests = GitHubClient.demoLists, pullRequestsError = null) }
            return
        }
        if (!force && prRefreshJob?.isActive == true) return
        prRefreshJob?.cancel()
        prRefreshJob = scope.launch {
            _state.update { it.copy(pullRequestsLoading = true, pullRequestsError = null) }
            val host = settings.value.githubHost.ifBlank { "github.com" }
            val res = withGitHubRetry(host) { token -> github.fetchPullLists(token, host) }
            res
                .onSuccess { lists ->
                    android.util.Log.d("SheprdGitHub", "Loaded PRs: mine=${lists.mine.size}, reviewRequested=${lists.reviewRequested.size}")
                    _state.update { it.copy(pullRequests = lists, pullRequestsLoading = false, pullRequestsError = null) }
                }
                .onFailure { err ->
                    if (err is CancellationException) throw err
                    val message = if (err.message == "NO_GITHUB_TOKEN") null else err.message
                    if (message != null) android.util.Log.w("SheprdGitHub", "PR refresh failed: $message")
                    _state.update { it.copy(pullRequestsLoading = false, pullRequestsError = message) }
                }
        }
    }

    suspend fun loadPullRequestDetail(host: String, owner: String, repo: String, number: Long): Result<PullRequestDetail> {
        val token = resolveGitHubToken(host)
        if (token.isBlank()) return Result.failure(IllegalStateException("Sign in to GitHub to inspect pull request details."))
        return runCatching { github.fetchPullDetail(token, host, owner, repo, number) }
    }

    fun refreshIssues(
        states: Set<IssueFilter.State> = IssueFilter.openStates,
        contributedOnly: Boolean = true,
        force: Boolean = true,
    ) {
        if (_state.value.demoMode) {
            _state.update { it.copy(issues = IssueDemoData.demoLists, issuesError = null) }
            return
        }
        if (!force && issueRefreshJob?.isActive == true) return
        issueRefreshJob?.cancel()
        issueRefreshJob = scope.launch {
            _state.update { it.copy(issuesLoading = true, issuesError = null) }
            val host = settings.value.githubHost.ifBlank { "github.com" }
            val knownRepos = _state.value.gitHubRepositories(host)
            val res = withGitHubRetry(host) { token ->
                val sanitizedKnown = GitHubClient.sanitizeRepositories(knownRepos)
                val searchedRepos = if (contributedOnly && sanitizedKnown.isNotEmpty()) {
                    runCatching { github.fetchContributedRepositories(token, host, sanitizedKnown) }
                        .getOrDefault(sanitizedKnown)
                } else {
                    sanitizedKnown
                }
                val searchesRecent = searchedRepos.isNotEmpty() || sanitizedKnown.isEmpty()
                github.fetchIssueLists(
                    token = token,
                    host = host,
                    states = states,
                    repositories = searchedRepos,
                    searchesRecent = searchesRecent,
                )
            }
            res
                .onSuccess { lists ->
                    android.util.Log.d("SheprdGitHub", "Loaded issues: count=${lists.items.size}, total=${lists.total}")
                    _state.update { it.copy(issues = lists, issuesLoading = false, issuesError = null) }
                }
                .onFailure { err ->
                    if (err is CancellationException) throw err
                    val message = if (err.message == "NO_GITHUB_TOKEN") null else err.message
                    if (message != null) android.util.Log.w("SheprdGitHub", "Issue refresh failed: $message")
                    _state.update { it.copy(issuesLoading = false, issuesError = message) }
                }
        }
    }

    suspend fun loadIssueDetail(host: String, owner: String, repo: String, number: Long): Result<IssueDetail> {
        if (_state.value.demoMode) {
            return Result.success(IssueDemoData.demoDetail(host, owner, repo, number))
        }
        val token = resolveGitHubToken(host)
        if (token.isBlank()) {
            return Result.failure(IllegalStateException("Sign in to GitHub in Settings to inspect issue details."))
        }
        return runCatching { github.fetchIssueDetail(token, host, owner, repo, number) }
    }

    suspend fun toggleIssueReaction(
        host: String,
        subjectId: String,
        content: ReactionContent,
        add: Boolean,
    ): Result<List<ReactionGroup>> {
        if (_state.value.demoMode) {
            return Result.success(listOf(ReactionGroup(content = content, count = if (add) 1 else 0, viewerHasReacted = add)).filter { it.count > 0 })
        }
        val token = resolveGitHubToken(host)
        if (token.isBlank()) {
            return Result.failure(IllegalStateException("Sign in to GitHub or share a computer's sign-in to react."))
        }
        return runCatching { github.setReaction(token, host, subjectId, content, add) }
    }

    fun clearCache() {
        repository.clearCache()
        _state.update { it.copy(notice = "Cache cleared") }
    }

    private suspend fun sessionFor(device: String): Pair<RemoteClient, String> {
        cachedSessions[device]?.let { return it }
        val machine = _state.value.machines.firstOrNull { it.computer.device == device }
            ?: error("Unknown computer")
        val key = DeviceKey.load(machine.computer)
        val directOrigins = machine.computer.sessionOrigins(machine.activeOrigin)
        val fallbackOrigins = relayManager.proxyOrigins(machine.computer).filter { it !in directOrigins }

        var lastError: Exception = IllegalStateException("Computer is offline")
        if (directOrigins.isNotEmpty()) {
            try {
                val winner = raceOrigins(directOrigins, machine.computer, key)
                cachedSessions[device] = winner
                return winner
            } catch (e: UnauthorizedDeviceException) {
                updateMachineStatus(device, MachineLinkState.REVOKED, diagnostic = e.message)
                throw e
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                lastError = e
            }
        }
        if (fallbackOrigins.isNotEmpty()) {
            try {
                val winner = raceOrigins(fallbackOrigins, machine.computer, key)
                cachedSessions[device] = winner
                return winner
            } catch (e: UnauthorizedDeviceException) {
                updateMachineStatus(device, MachineLinkState.REVOKED, diagnostic = e.message)
                throw e
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                lastError = e
            }
        }
        throw lastError
    }

    /** Races [origins] in parallel, returning the first authenticated session and cancelling the rest. */
    private suspend fun raceOrigins(
        origins: List<String>,
        computer: Computer,
        key: DeviceKey,
    ): Pair<RemoteClient, String> = coroutineScope {
        val results = Channel<Result<Pair<RemoteClient, String>>>(origins.size)
        for (origin in origins) {
            launch {
                val res = try {
                    val client = RemoteClient(origin, computer.fingerprint)
                    val session = client.startSession(computer.device, key)
                    Result.success(client to session.token)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Result.failure(e)
                }
                results.send(res)
            }
        }
        var lastError: Throwable = IllegalStateException("Computer is offline")
        repeat(origins.size) {
            val res = results.receive()
            res.getOrNull()?.let { winner ->
                coroutineContext.cancelChildren()
                return@coroutineScope winner
            }
            val err = res.exceptionOrNull()
            if (err is UnauthorizedDeviceException) {
                coroutineContext.cancelChildren()
                throw err
            }
            if (err != null) lastError = err
        }
        throw (lastError as? Exception) ?: IllegalStateException(lastError.message ?: "Computer is offline")
    }

    private fun startLink(computer: Computer) {
        activeLinks.remove(computer.device)?.stop()
        val runner = LinkRunner(computer)
        activeLinks[computer.device] = runner
        runner.start()
    }

    private fun stopAllLinks() {
        activeLinks.values.forEach { it.stop() }
        activeLinks.clear()
        cachedSessions.clear()
        relayManager.closeAll()
    }

    private fun subscribe(device: String, view: LiveView, size: TermSize? = null) {
        subscribedViews.getOrPut(device) { ConcurrentHashMap.newKeySet() }.add(view)
        activeLinks[device]?.send(LiveRequest.Subscribe(view, size = size))
    }

    private fun unsubscribe(device: String, view: LiveView) {
        subscribedViews[device]?.remove(view)
        activeLinks[device]?.send(LiveRequest.Unsubscribe(view))
    }

    private fun updateMachineStatus(device: String, status: MachineLinkState, origin: String? = null, diagnostic: String? = null) {
        _state.update { st ->
            st.copy(
                machines = st.machines.map { m ->
                    if (m.computer.device == device) {
                        m.copy(
                            status = status,
                            activeOrigin = origin ?: m.activeOrigin,
                            diagnostic = diagnostic,
                        )
                    } else m
                },
            )
        }
    }

    private fun handleLiveEvent(device: String, event: LiveEvent) {
        when (event) {
            is LiveEvent.HomeEvent -> {
                val hadGitHubHosts = !event.home.githubHosts.isNullOrEmpty()
                _state.update { st ->
                    st.copy(
                        machines = st.machines.map { m ->
                            if (m.computer.device == device) m.copy(home = event.home, status = MachineLinkState.ONLINE, diagnostic = null) else m
                        },
                    )
                }
                if (!_state.value.demoMode && hadGitHubHosts) {
                    if (_state.value.pullRequests == null) {
                        refreshPullRequests(force = false)
                    }
                    if (_state.value.issues == null) {
                        refreshIssues(force = false)
                    }
                }
                scheduleCacheSave()
                syncSystemSurfaces()
            }

            is LiveEvent.ChatSnapshotEvent -> {
                val key = PaneKey(device, event.pane)
                chatFlushJobs.remove(key)?.cancel()
                pendingChatChanges.remove(key)
                chats.getOrPut(key) { MutableStateFlow(ChatViewState(key)) }.value =
                    ChatViewState(key, event.transcript, event.cursor, event.connected, null)
            }

            is LiveEvent.ChatResumed -> {
                val key = PaneKey(device, event.pane)
                chats[key]?.update { it.copy(cursor = event.cursor, connected = event.connected, problem = null) }
            }

            is LiveEvent.ChatChanges -> {
                val key = PaneKey(device, event.pane)
                val queue = pendingChatChanges.getOrPut(key) { mutableListOf() }
                synchronized(queue) { queue.addAll(event.changes) }
                if (chatFlushJobs[key]?.isActive != true) {
                    chatFlushJobs[key] = scope.launch {
                        // Coalesce bursty streaming token deltas into ~25 Hz state emissions.
                        delay(40L)
                        flushChatChanges(key)
                    }
                }
            }

            is LiveEvent.ChatConnection -> {
                chats[PaneKey(device, event.pane)]?.update { it.copy(connected = event.connected) }
            }

            is LiveEvent.TermScreenEvent -> {
                val key = PaneKey(device, event.pane)
                terms.getOrPut(key) { MutableStateFlow(TermViewState(key)) }.update {
                    it.copy(screen = event.toScreen(), problem = null)
                }
            }

            is LiveEvent.ErrorEvent -> {
                when (val refused = event.refusedView()) {
                    is LiveView.Chat -> chats[PaneKey(device, refused.pane)]?.update { it.copy(problem = event.message) }
                    is LiveView.Term -> terms[PaneKey(device, refused.pane)]?.update { it.copy(problem = event.message) }
                    else -> _state.update { it.copy(notice = event.message) }
                }
            }

            is LiveEvent.Bye -> {
                cachedSessions.remove(device)
                if (event.reason == "revoked") {
                    updateMachineStatus(device, MachineLinkState.REVOKED, diagnostic = "Device was revoked on computer")
                }
            }

            is LiveEvent.Reload -> {
                val view = event.liveView()
                activeLinks[device]?.send(LiveRequest.Subscribe(view))
            }
        }
    }

    private fun flushChatChanges(key: PaneKey) {
        val queue = pendingChatChanges[key] ?: return
        val batch = synchronized(queue) {
            if (queue.isEmpty()) return
            val copy = queue.toList()
            queue.clear()
            copy
        }
        chats[key]?.update { st ->
            var transcript = st.transcript ?: return@update st
            var cursor = st.cursor
            for (cc in batch) {
                transcript = runCatching { transcript.applyChange(cc.change) }.getOrDefault(transcript)
                cursor = cc.cursor
            }
            st.copy(transcript = transcript, cursor = cursor)
        }
    }

    private fun scheduleCacheSave() {
        if (cacheSaveJob?.isActive == true) return
        cacheSaveJob = scope.launch {
            delay(3_000L)
            val cacheMap = _state.value.machines.mapNotNull { m -> m.home?.let { m.computer.device to it } }.toMap()
            runCatching { repository.saveCachedHomes(cacheMap) }
        }
    }

    private fun syncSystemSurfaces() {
        val st = _state.value
        val cfg = settings.value
        val sig = buildString {
            append(st.waitingCount).append('|')
            append(cfg.liveStyle.name).append('|').append(cfg.activityGrouping.name).append('|')
            for (m in st.machines) {
                append(m.computer.device).append(':').append(m.status.ordinal)
                    .append(':').append(m.home?.waiting ?: -1)
                    .append(':').append(m.home?.working ?: -1).append(';')
            }
        }
        if (sig == lastSurfaceSignature) return
        lastSurfaceSignature = sig
        if (surfaceSyncJob?.isActive == true) return
        surfaceSyncJob = scope.launch {
            delay(1_000L)
            val latestSt = _state.value
            val latestCfg = settings.value
            runCatching { NeedsYouWidget.refresh(context) }
            runCatching { SheprdNotifications.syncLiveProgress(context, latestSt, latestCfg) }
        }
    }

    /** Called when FCM issues or rotates this phone's registration token. */
    fun onFcmTokenRefreshed(token: String) {
        push.onFcmToken(token)
        syncAllPushRegistrations()
    }

    /** Turns Push Relay on or off across all paired computers (clearing & revoking handles when off). */
    fun setPushRelayEnabled(enabled: Boolean) {
        scope.launch {
            repository.updateSettings { it.copy(pushRelayEnabled = enabled) }
            if (!enabled) {
                val online = _state.value.machines.mapNotNull { m ->
                    val (client, bearer) = cachedSessions[m.computer.device] ?: return@mapNotNull null
                    Triple(m.computer, client, bearer)
                }
                push.disablePushRelay(online)
            } else {
                push.refreshFcmTokenIfAvailable { onFcmTokenRefreshed(it) }
                syncAllPushRegistrations()
            }
        }
    }

    /** Sends a sealed test push from the specified paired computer through the push relay. */
    fun sendComputerTestPush(deviceId: String) {
        scope.launch {
            val machine = _state.value.machines.firstOrNull { it.computer.device == deviceId } ?: return@launch
            val (client, bearer) = runCatching { sessionFor(deviceId) }.getOrNull() ?: return@launch
            push.sendComputerTestPush(machine.computer, client, bearer)
        }
    }

    /** Sends a self-test push straight from this phone through the push relay. */
    fun sendSelfTestPush() {
        scope.launch { push.sendSelfTestPush() }
    }

    private fun syncAllPushRegistrations() {
        if (_state.value.demoMode) return
        scope.launch {
            for (m in _state.value.machines) {
                val (client, bearer) = cachedSessions[m.computer.device] ?: continue
                push.syncComputerRegistration(
                    computer = m.computer,
                    client = client,
                    bearer = bearer,
                    isPushRelayEnabled = { settings.value.pushRelayEnabled },
                    liveStyle = { settings.value.liveStyle },
                )
            }
        }
    }

    private inner class LinkRunner(private val computer: Computer) {
        private var job: Job? = null
        @Volatile private var ws: WebSocket? = null
        @Volatile private var attemptStartedMs: Long = 0L

        val isOpen: Boolean get() = ws != null

        fun isStalled(nowMs: Long): Boolean = ws == null && nowMs - attemptStartedMs > 3_000L

        fun start() {
            job?.cancel()
            job = scope.launch {
                var backoffMs = 1500L
                while (isActive) {
                    attemptStartedMs = android.os.SystemClock.elapsedRealtime()
                    updateMachineStatus(computer.device, MachineLinkState.CONNECTING)
                    try {
                        val (client, bearer) = sessionFor(computer.device)
                        val done = kotlinx.coroutines.CompletableDeferred<Unit>()
                        // This socket's home, which each `home_changes` builds on.
                        val liveHome = LiveHome()
                        val socket = client.openLiveSocket(
                            bearer,
                            object : WebSocketListener() {
                                override fun onOpen(webSocket: WebSocket, response: Response) {
                                    ws = webSocket
                                    backoffMs = 1500L
                                    android.util.Log.d("SheprdLive", "WS open origin=${client.origin} device=${computer.device}")
                                    updateMachineStatus(computer.device, MachineLinkState.ONLINE, origin = client.origin)
                                    webSocket.send(LiveRequest.Subscribe(LiveView.Home).toJsonObject().toString())
                                    subscribedViews[computer.device]?.forEach { v ->
                                        webSocket.send(LiveRequest.Subscribe(v).toJsonObject().toString())
                                    }
                                    scope.launch {
                                        val currentComputer = _state.value.machines
                                            .firstOrNull { it.computer.device == computer.device }
                                            ?.computer ?: computer
                                        push.syncComputerRegistration(
                                            computer = currentComputer,
                                            client = client,
                                            bearer = bearer,
                                            isPushRelayEnabled = { settings.value.pushRelayEnabled },
                                            liveStyle = { settings.value.liveStyle },
                                        )
                                        val updatedRelay = relayManager.syncRelayEnrollment(currentComputer, client, bearer)
                                        if (updatedRelay != null && updatedRelay != currentComputer.relay) {
                                            updateComputer(computer.device) { it.copy(relay = updatedRelay) }
                                        }
                                        fleetMembership.onComputerOnline(currentComputer, client, bearer)
                                        hostLinks.onComputerOnline(currentComputer)
                                    }
                                }

                                override fun onMessage(webSocket: WebSocket, text: String) {
                                    // A home change that cannot be applied ends the socket.
                                    runCatching { liveHome.event(text) }
                                        .onSuccess { event ->
                                            if (event != null) {
                                                android.util.Log.d("SheprdLive", "WS event=${event::class.simpleName} (${text.length} chars)")
                                                handleLiveEvent(computer.device, event)
                                            } else {
                                                android.util.Log.w("SheprdLive", "Unrecognized/undecodable live event (${text.length} chars, prefix=${text.take(160)})")
                                            }
                                        }
                                        .onFailure { err ->
                                            android.util.Log.w("SheprdLive", "Live socket event failed (${err.message}); reconnecting")
                                            webSocket.cancel()
                                        }
                                }

                                override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                                    android.util.Log.w("SheprdLive", "WS failure: ${t::class.simpleName}: ${t.message} code=${response?.code}")
                                    ws = null
                                    cachedSessions.remove(computer.device)
                                    updateMachineStatus(computer.device, MachineLinkState.OFFLINE, diagnostic = t.message)
                                    done.complete(Unit)
                                }

                                override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                                    android.util.Log.d("SheprdLive", "WS closed code=$code reason=$reason")
                                    ws = null
                                    done.complete(Unit)
                                }
                            },
                        )
                        ws = socket
                        done.await()
                    } catch (e: UnauthorizedDeviceException) {
                        updateMachineStatus(computer.device, MachineLinkState.REVOKED, diagnostic = e.message)
                        return@launch
                    } catch (e: Exception) {
                        updateMachineStatus(computer.device, MachineLinkState.OFFLINE, diagnostic = e.message)
                    }
                    delay(backoffMs)
                    backoffMs = (backoffMs * 2).coerceAtMost(30_000L)
                }
            }
        }

        fun send(request: LiveRequest) {
            ws?.send(request.toJsonObject().toString())
        }

        fun reconnectNow() {
            ws?.close(1000, "reconnect")
            start()
        }

        fun stop() {
            job?.cancel()
            ws?.close(1000, "stopped")
            ws = null
        }
    }
}
