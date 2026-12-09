package org.sheprd.remote.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Fingerprint
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.rounded.Forum
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationRail
import androidx.compose.material3.NavigationRailItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.annotation.DrawableRes
import androidx.fragment.app.FragmentActivity
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.launch
import org.sheprd.model.AgentRoute
import org.sheprd.model.AgentScreen
import org.sheprd.model.PaneKey
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.R
import org.sheprd.remote.data.AgentDriver
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.system.BiometricGuard
import org.sheprd.remote.ui.chat.ChatScreen
import org.sheprd.remote.ui.components.AgentBannerCard
import org.sheprd.remote.ui.components.AgentGuideBar
import org.sheprd.remote.ui.components.EmptyStateView
import org.sheprd.remote.ui.components.LocalAgentHighlight
import org.sheprd.remote.ui.github.GitHubScreen
import org.sheprd.remote.ui.home.HomeScreen
import org.sheprd.remote.SheprdApp
import org.sheprd.remote.ui.deploy.ServerDeploySheet
import org.sheprd.remote.ui.pairing.PairSheet
import org.sheprd.remote.ui.settings.SettingsPage
import org.sheprd.remote.ui.settings.SettingsScreen
import org.sheprd.remote.ui.terminal.TerminalScreen
import org.sheprd.remote.ui.voice.VoiceCommandSheet
import org.sheprd.remote.ui.workspaces.ChangesScreen
import org.sheprd.remote.ui.workspaces.ComputerDetailScreen
import org.sheprd.remote.ui.workspaces.DeployingServerRow
import org.sheprd.remote.ui.workspaces.NewProjectSheet
import org.sheprd.remote.ui.workspaces.NewWorkspaceSheet
import org.sheprd.remote.ui.workspaces.WorkspaceDetailScreen
import org.sheprd.remote.ui.workspaces.WorkspacesScreen

enum class RootTab(
    val label: String,
    val icon: ImageVector? = null,
    @DrawableRes val iconRes: Int? = null,
) {
    HOME("Home", icon = Icons.Default.Home),
    WORKSPACES("Workspaces", icon = Icons.Default.Layers),
    GITHUB("GitHub", iconRes = R.drawable.ic_github_mark),
    SETTINGS("Settings", icon = Icons.Default.Settings),
}

@Composable
private fun RootTabIcon(tab: RootTab) {
    val vector = tab.icon
    if (vector != null) {
        Icon(vector, contentDescription = tab.label)
    } else if (tab.iconRes != null) {
        Icon(painter = painterResource(tab.iconRes), contentDescription = tab.label, modifier = Modifier.size(24.dp))
    }
}

sealed class DetailRoute {
    data class Chat(val key: PaneKey, val title: String) : DetailRoute()
    data class Term(val key: PaneKey, val title: String) : DetailRoute()
    data class Workspace(val key: WorkspaceKey) : DetailRoute()
    data class Changes(val key: WorkspaceKey) : DetailRoute()
    data class Computer(val device: String) : DetailRoute()
}

data class PendingDeepLink(
    val openVoice: Boolean = false,
    val openNewWorkspace: Boolean = false,
    val openChat: PaneKey? = null,
)

/**
 * Adaptive root layout à la Android:
 * - Compact phones (< 600dp): Material 3 bottom [NavigationBar] + predictive back detail stack
 * - Foldables & Tablets (>= 600dp): Material 3 [NavigationRail] + split List/Detail pane layout
 * - Biometric App Lock curtain when enabled in Settings
 */
@Composable
fun RootScreen(
    fleet: FleetController,
    activity: FragmentActivity?,
    deepLink: PendingDeepLink?,
    onDeepLinkConsumed: () -> Unit,
) {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val deployController = SheprdApp.from(LocalContext.current).serverDeploy
    val deployUi by deployController.ui.collectAsState()
    // A server being deployed is listed in Workspaces, so the tabs show for it too.
    val showsTabs = state.hasComputers || deployUi.showsInWorkspaces
    val scope = rememberCoroutineScope()
    val snackbar = remember { SnackbarHostState() }

    var tab by remember { mutableStateOf(RootTab.HOME) }
    var tabRetapTick by remember { mutableIntStateOf(0) }
    var settingsPage by remember { mutableStateOf(SettingsPage.HUB) }
    var detailStack by remember { mutableStateOf<List<DetailRoute>>(emptyList()) }
    var showPair by remember { mutableStateOf(false) }
    var showDeployServer by remember { mutableStateOf(false) }
    var showVoice by remember { mutableStateOf(false) }
    var newWorkspaceTarget by remember { mutableStateOf<Pair<String?, String?>?>(null) }
    var newProjectDevice by remember { mutableStateOf<String?>(null) }
    var unlocked by remember(settings.requireBiometricLock) { mutableStateOf(!settings.requireBiometricLock) }
    var lockMessage by remember { mutableStateOf<String?>(null) }
    val lifecycleOwner = LocalLifecycleOwner.current

    // Re-lock whenever Sheprd leaves the foreground while app lock is enabled.
    DisposableEffect(lifecycleOwner, settings.requireBiometricLock) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_STOP && settings.requireBiometricLock) {
                unlocked = false
                fleet.driver.unlocked = false
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    fun selectTab(target: RootTab) {
        if (tab == target) {
            tabRetapTick++
        } else {
            tab = target
            if (target != RootTab.SETTINGS) settingsPage = SettingsPage.HUB
        }
    }

    fun push(route: DetailRoute) {
        detailStack = detailStack + route
    }

    fun pop() {
        if (detailStack.isNotEmpty()) detailStack = detailStack.dropLast(1)
    }

    // What agents driving this app (`sheprd phone`) may know of, and the screens they open.
    val agentBanner by fleet.driver.banner.collectAsState()
    val agentGuide by fleet.driver.guide.collectAsState()
    val agentHighlight by fleet.driver.highlight.collectAsState()

    fun showAgent(navigation: AgentDriver.Navigation) {
        // A tab at its root: an agent asking for a tab means the tab, not
        // the page last open over it.
        fun showTab(target: RootTab) {
            detailStack = emptyList()
            tab = target
        }
        when (val route = navigation.route) {
            is AgentRoute.Chat -> detailStack = listOf(DetailRoute.Chat(route.key, route.title))
            is AgentRoute.Term -> detailStack = listOf(DetailRoute.Term(route.key, route.title))
            is AgentRoute.Workspace -> detailStack = listOf(DetailRoute.Workspace(route.key))
            is AgentRoute.Changes -> detailStack = listOf(DetailRoute.Changes(route.key))
            null -> when (val screen = navigation.screen) {
                AgentScreen.Home -> showTab(RootTab.HOME)
                AgentScreen.Workspaces -> showTab(RootTab.WORKSPACES)
                AgentScreen.PullRequests -> showTab(RootTab.GITHUB)
                AgentScreen.Settings -> { showTab(RootTab.SETTINGS); settingsPage = SettingsPage.HUB }
                is AgentScreen.SettingsPage -> { showTab(RootTab.SETTINGS); settingsPage = SettingsPage.of(screen.page) }
                AgentScreen.NewWorkspace -> newWorkspaceTarget = navigation.device to null
                is AgentScreen.Computer ->
                    if (detailStack.lastOrNull() != DetailRoute.Computer(screen.computer)) push(DetailRoute.Computer(screen.computer))
                else -> Unit
            }
        }
    }

    LaunchedEffect(unlocked) { fleet.driver.unlocked = unlocked }
    LaunchedEffect(tab, detailStack, settingsPage, newWorkspaceTarget, showVoice) {
        fleet.driver.front = agentFront(tab, settingsPage, detailStack.lastOrNull(), newWorkspaceTarget, showVoice)
    }
    LaunchedEffect(fleet) { fleet.driver.navigations.collect(::showAgent) }
    fun tappedAgent(item: AgentDriver.Banner) {
        fleet.driver.tapped(item, state.machines)?.let(::showAgent)
    }

    LaunchedEffect(state.notice) {
        val msg = state.notice ?: return@LaunchedEffect
        snackbar.showSnackbar(msg)
        fleet.clearNotice()
    }

    LaunchedEffect(deepLink) {
        if (deepLink == null) return@LaunchedEffect
        if (deepLink.openVoice) showVoice = true
        if (deepLink.openNewWorkspace) newWorkspaceTarget = null to null
        deepLink.openChat?.let { key -> push(DetailRoute.Chat(key, "Chat")) }
        onDeepLinkConsumed()
    }

    // Biometric lock screen
    if (settings.requireBiometricLock && !unlocked) {
        LaunchedEffect(settings.requireBiometricLock, unlocked) {
            if (activity != null) {
                val unavailable = BiometricGuard.availabilityMessage(activity)
                if (unavailable != null) {
                    lockMessage = unavailable
                } else {
                    lockMessage = null
                    unlocked = BiometricGuard.confirm(activity, "Unlock Sheprd", "Verify your identity to access your computers.")
                }
            }
        }
        Surface(modifier = Modifier.fillMaxSize()) {
            Column(
                modifier = Modifier.fillMaxSize().padding(32.dp),
                verticalArrangement = Arrangement.Center,
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Icon(Icons.Default.Fingerprint, contentDescription = null, modifier = Modifier.size(64.dp), tint = MaterialTheme.colorScheme.primary)
                Spacer(Modifier.height(16.dp))
                Text("Sheprd is locked", style = MaterialTheme.typography.headlineSmall, fontWeight = FontWeight.Bold)
                lockMessage?.let { msg ->
                    Spacer(Modifier.height(8.dp))
                    Text(
                        msg,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                        textAlign = TextAlign.Center,
                    )
                }
                Spacer(Modifier.height(16.dp))
                Button(onClick = {
                    scope.launch {
                        if (activity != null) {
                            val unavailable = BiometricGuard.availabilityMessage(activity)
                            if (unavailable != null) {
                                lockMessage = unavailable
                            } else {
                                lockMessage = null
                                unlocked = BiometricGuard.confirm(activity, "Unlock Sheprd", "Verify your identity to access your computers.")
                            }
                        }
                    }
                }) { Text("Unlock") }
            }
        }
        return
    }

    BackHandler(enabled = detailStack.isNotEmpty()) { pop() }

    CompositionLocalProvider(LocalAgentHighlight provides agentHighlight) {
    Column(modifier = Modifier.fillMaxSize()) {
    agentGuide?.let { guide ->
        AgentGuideBar(guide, onOpen = { tappedAgent(guide) }, onDismiss = { fleet.driver.dismiss(guide) })
    }
    Box(
        modifier = Modifier
            .weight(1f)
            .fillMaxWidth()
            // The guide's bar takes the status bar's room above the app.
            .then(if (agentGuide != null) Modifier.consumeWindowInsets(WindowInsets.statusBars) else Modifier),
    ) {
        BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val isWide = maxWidth >= 600.dp && showsTabs

        if (isWide) {
            // Foldable / Tablet Adaptive Split View: NavigationRail + List Pane + Detail Pane
            Scaffold(
                snackbarHost = { SnackbarHost(snackbar) },
                contentWindowInsets = WindowInsets.navigationBars,
            ) { padding ->
                Row(modifier = Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding)) {
                    NavigationRail {
                        RootTab.entries.forEach { t ->
                            NavigationRailItem(
                                selected = tab == t,
                                onClick = { selectTab(t) },
                                label = { Text(t.label) },
                                icon = {
                                    if (t == RootTab.HOME && state.waitingCount > 0) {
                                        BadgedBox(badge = { Badge { Text("${state.waitingCount}") } }) {
                                            RootTabIcon(t)
                                        }
                                    } else {
                                        RootTabIcon(t)
                                    }
                                },
                            )
                        }
                    }
                    VerticalDivider()
                    Box(modifier = Modifier.width(360.dp).fillMaxHeight()) {
                        TabRootContent(
                            tab = tab,
                            scrollToTopTrigger = tabRetapTick,
                            settingsPage = settingsPage,
                            fleet = fleet,
                            activity = activity,
                            onOpenChat = { k, t -> detailStack = listOf(DetailRoute.Chat(k, t)) },
                            onOpenTerm = { k, t -> detailStack = listOf(DetailRoute.Term(k, t)) },
                            onOpenWorkspace = { k -> detailStack = listOf(DetailRoute.Workspace(k)) },
                            onOpenComputer = { d -> detailStack = listOf(DetailRoute.Computer(d)) },
                            onOpenPair = { showPair = true },
                            onOpenDeployServer = { showDeployServer = true },
                            deploying = DeployingServerRow.from(deployUi),
                            onDismissFailedDeploy = deployController::dismissFailedDeploy,
                            onOpenVoice = { showVoice = true },
                            onNewWorkspace = { d, f -> newWorkspaceTarget = d to f },
                            onNewProject = { d -> newProjectDevice = d },
                            onOpenGitHubSettings = { tab = RootTab.SETTINGS; settingsPage = SettingsPage.GITHUB },
                            onSettingsPageChange = { settingsPage = it },
                        )
                    }
                    VerticalDivider()
                    Box(modifier = Modifier.weight(1f).fillMaxHeight()) {
                        val current = detailStack.lastOrNull()
                        if (current == null) {
                            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                                EmptyStateView(
                                    title = "Pick a chat or workspace",
                                    subtitle = "Agents waiting on your approval appear at the top of Home.",
                                    icon = Icons.Rounded.Forum,
                                    accent = MaterialTheme.colorScheme.primary,
                                )
                            }
                        } else {
                            DetailContent(
                                route = current,
                                fleet = fleet,
                                activity = activity,
                                showBack = detailStack.size > 1,
                                onBack = ::pop,
                                onPush = ::push,
                            )
                        }
                    }
                }
            }
        } else {
            // Compact Phone Layout: Material 3 NavigationBar + Full-screen Detail Stack
            val currentDetail = detailStack.lastOrNull()
            Scaffold(
                snackbarHost = { SnackbarHost(snackbar) },
                contentWindowInsets = WindowInsets.navigationBars,
                bottomBar = {
                    if (currentDetail == null && showsTabs) {
                        NavigationBar {
                            RootTab.entries.forEach { t ->
                                NavigationBarItem(
                                    selected = tab == t,
                                    onClick = { selectTab(t) },
                                    label = { Text(t.label) },
                                    icon = {
                                        if (t == RootTab.HOME && state.waitingCount > 0) {
                                            BadgedBox(badge = { Badge { Text("${state.waitingCount}") } }) {
                                                RootTabIcon(t)
                                            }
                                        } else {
                                            RootTabIcon(t)
                                        }
                                    },
                                )
                            }
                        }
                    }
                },
            ) { padding ->
                Box(modifier = Modifier.fillMaxSize().padding(padding).consumeWindowInsets(padding)) {
                    if (currentDetail != null) {
                        DetailContent(
                            route = currentDetail,
                            fleet = fleet,
                            activity = activity,
                            showBack = true,
                            onBack = ::pop,
                            onPush = ::push,
                        )
                    } else {
                        TabRootContent(
                            tab = tab,
                            scrollToTopTrigger = tabRetapTick,
                            settingsPage = settingsPage,
                            fleet = fleet,
                            activity = activity,
                            onOpenChat = { k, t -> push(DetailRoute.Chat(k, t)) },
                            onOpenTerm = { k, t -> push(DetailRoute.Term(k, t)) },
                            onOpenWorkspace = { k -> push(DetailRoute.Workspace(k)) },
                            onOpenComputer = { d -> push(DetailRoute.Computer(d)) },
                            onOpenPair = { showPair = true },
                            onOpenDeployServer = { showDeployServer = true },
                            deploying = DeployingServerRow.from(deployUi),
                            onDismissFailedDeploy = deployController::dismissFailedDeploy,
                            onOpenVoice = { showVoice = true },
                            onNewWorkspace = { d, f -> newWorkspaceTarget = d to f },
                            onNewProject = { d -> newProjectDevice = d },
                            onOpenGitHubSettings = { tab = RootTab.SETTINGS; settingsPage = SettingsPage.GITHUB },
                            onSettingsPageChange = { settingsPage = it },
                        )
                    }
                }
            }
        }
        // A passing note shows unless a guide holds the top.
        agentBanner?.takeIf { agentGuide == null }?.let { banner ->
            AgentBannerCard(
                banner,
                onOpen = { tappedAgent(banner) },
                onDismiss = { fleet.driver.dismiss(banner) },
                modifier = Modifier.align(Alignment.TopCenter),
            )
        }
    }
    }
    }

    if (showPair) {
        PairSheet(
            fleet = fleet,
            onDismiss = { showPair = false },
            onOpenDeployServer = { showDeployServer = true },
        )
    }

    if (showDeployServer) {
        ServerDeploySheet(
            controller = deployController,
            onDismiss = { showDeployServer = false },
            onOpenWorkspaces = {
                showDeployServer = false
                showPair = false
                selectTab(RootTab.WORKSPACES)
            },
        )
    }

    if (showVoice) {
        VoiceCommandSheet(
            fleet = fleet,
            onDismiss = { showVoice = false },
            onOpenChat = { key, title -> push(DetailRoute.Chat(key, title)) },
        )
    }

    newWorkspaceTarget?.let { (dev, folder) ->
        NewWorkspaceSheet(
            fleet = fleet,
            initialDevice = dev,
            initialFolder = folder,
            onDismiss = { newWorkspaceTarget = null },
            onCreated = { pane -> if (pane != null) push(DetailRoute.Chat(pane, "New Chat")) },
        )
    }

        newProjectDevice?.let { dev ->
            NewProjectSheet(fleet = fleet, device = dev, onDismiss = { newProjectDevice = null })
        }
    }
}

/**
 * The screen in front, as an agent driving this app reads it: null for one
 * no `control::phone::Screen` names, such as the voice sheet.
 */
private fun agentFront(
    tab: RootTab,
    settingsPage: SettingsPage,
    detail: DetailRoute?,
    newWorkspace: Pair<String?, String?>?,
    voice: Boolean,
): AgentDriver.Front? = when {
    newWorkspace != null -> AgentDriver.Front(AgentScreen.NewWorkspace.toJson(), newWorkspace.first)
    voice -> null
    else -> when (detail) {
        null -> when (tab) {
            RootTab.HOME -> AgentDriver.Front(AgentScreen.Home.toJson())
            RootTab.WORKSPACES -> AgentDriver.Front(AgentScreen.Workspaces.toJson())
            RootTab.GITHUB -> AgentDriver.Front(AgentScreen.PullRequests.toJson())
            RootTab.SETTINGS -> when {
                settingsPage == SettingsPage.HUB -> AgentDriver.Front(AgentScreen.Settings.toJson())
                else -> settingsPage.agentPage?.let { AgentDriver.Front(AgentScreen.SettingsPage(it).toJson()) }
            }
        }
        // Another computer hears nothing of which computer's page is open.
        is DetailRoute.Computer -> AgentDriver.Front(AgentDriver.computerScreen(detail.device), detail.device)
        is DetailRoute.Chat -> AgentDriver.paneScreen("chat", "pane", detail.key.pane, detail.key.device)
        is DetailRoute.Term -> AgentDriver.paneScreen("term", "pane", detail.key.pane, detail.key.device)
        is DetailRoute.Workspace -> AgentDriver.paneScreen("workspace", "workspace", detail.key.workspace, detail.key.device)
        is DetailRoute.Changes -> AgentDriver.paneScreen("changes", "workspace", detail.key.workspace, detail.key.device)
    }
}

@Composable
private fun TabRootContent(
    tab: RootTab,
    scrollToTopTrigger: Int,
    settingsPage: SettingsPage,
    fleet: FleetController,
    activity: FragmentActivity?,
    onOpenChat: (PaneKey, String) -> Unit,
    onOpenTerm: (PaneKey, String) -> Unit,
    onOpenWorkspace: (WorkspaceKey) -> Unit,
    onOpenComputer: (String) -> Unit,
    onOpenPair: () -> Unit,
    onOpenDeployServer: () -> Unit,
    deploying: DeployingServerRow?,
    onDismissFailedDeploy: () -> Unit,
    onOpenVoice: () -> Unit,
    onNewWorkspace: (String?, String?) -> Unit,
    onNewProject: (String) -> Unit,
    onOpenGitHubSettings: () -> Unit,
    onSettingsPageChange: (SettingsPage) -> Unit,
) {
    when (tab) {
        RootTab.HOME -> HomeScreen(
            fleet = fleet,
            activity = activity,
            scrollToTopTrigger = scrollToTopTrigger,
            onOpenChat = onOpenChat,
            onOpenTerm = onOpenTerm,
            onOpenWorkspace = onOpenWorkspace,
            onOpenPair = onOpenPair,
            onOpenDeployServer = onOpenDeployServer,
            onOpenVoice = onOpenVoice,
            onNewWorkspace = { onNewWorkspace(null, null) },
        )

        RootTab.WORKSPACES -> WorkspacesScreen(
            fleet = fleet,
            scrollToTopTrigger = scrollToTopTrigger,
            deploying = deploying,
            onOpenDeployServer = onOpenDeployServer,
            onDismissFailedDeploy = onDismissFailedDeploy,
            onOpenWorkspace = onOpenWorkspace,
            onOpenComputer = onOpenComputer,
            onNewProject = onNewProject,
            onNewWorkspace = onNewWorkspace,
        )

        RootTab.GITHUB -> GitHubScreen(
            fleet = fleet,
            scrollToTopTrigger = scrollToTopTrigger,
            onOpenWorkspace = onOpenWorkspace,
            onOpenChat = onOpenChat,
            onOpenTerm = onOpenTerm,
            onOpenGitHubSettings = onOpenGitHubSettings,
        )

        RootTab.SETTINGS -> SettingsScreen(
            fleet = fleet,
            activity = activity,
            initialPage = settingsPage,
            onPageChange = onSettingsPageChange,
            scrollToTopTrigger = scrollToTopTrigger,
            onOpenPair = onOpenPair,
            onOpenDeployServer = onOpenDeployServer,
            onOpenComputer = onOpenComputer,
        )
    }
}

@Composable
private fun DetailContent(
    route: DetailRoute,
    fleet: FleetController,
    activity: FragmentActivity?,
    showBack: Boolean,
    onBack: () -> Unit,
    onPush: (DetailRoute) -> Unit,
) {
    when (route) {
        is DetailRoute.Chat -> ChatScreen(
            fleet = fleet,
            key = route.key,
            fallbackTitle = route.title,
            activity = activity,
            showBack = showBack,
            onBack = onBack,
            onOpenWorkspace = { onPush(DetailRoute.Workspace(it)) },
            onOpenTerm = { k, t -> onPush(DetailRoute.Term(k, t)) },
        )

        is DetailRoute.Term -> TerminalScreen(
            fleet = fleet,
            key = route.key,
            title = route.title,
            showBack = showBack,
            onBack = onBack,
            onSwitchPane = { k, t -> onPush(DetailRoute.Term(k, t)) },
            onOpenConvertedChat = { k, t -> onPush(DetailRoute.Chat(k, t)) },
        )

        is DetailRoute.Workspace -> WorkspaceDetailScreen(
            fleet = fleet,
            key = route.key,
            onBack = onBack,
            onOpenChat = { k, t -> onPush(DetailRoute.Chat(k, t)) },
            onOpenTerm = { k, t -> onPush(DetailRoute.Term(k, t)) },
            onOpenChanges = { onPush(DetailRoute.Changes(it)) },
            onOpenComputer = { onPush(DetailRoute.Computer(it)) },
        )

        is DetailRoute.Changes -> ChangesScreen(
            fleet = fleet,
            key = route.key,
            onBack = onBack,
        )

        is DetailRoute.Computer -> ComputerDetailScreen(
            fleet = fleet,
            device = route.device,
            onBack = onBack,
        )
    }
}
