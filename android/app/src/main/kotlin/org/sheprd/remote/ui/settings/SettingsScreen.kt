package org.sheprd.remote.ui.settings

import android.content.Intent
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.BrightnessAuto
import androidx.compose.material.icons.rounded.BugReport
import androidx.compose.material.icons.rounded.ChatBubbleOutline
import androidx.compose.material.icons.rounded.Code
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.EditNote
import androidx.compose.material.icons.rounded.DarkMode
import androidx.compose.material.icons.rounded.DataUsage
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Hub
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.Keyboard
import androidx.compose.material.icons.rounded.LightMode
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.rounded.Notifications
import androidx.compose.material.icons.rounded.OpenInBrowser
import androidx.compose.material.icons.rounded.Palette
import androidx.compose.material.icons.rounded.Router
import androidx.compose.material.icons.rounded.Science
import androidx.compose.material.icons.rounded.Star
import androidx.compose.material.icons.rounded.TextFields
import androidx.compose.material.icons.rounded.WarningAmber
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import org.sheprd.model.AgentSettingsPage
import org.sheprd.model.AppAppearance
import org.sheprd.model.AppFeedback
import org.sheprd.model.LinkOpening
import org.sheprd.model.ProviderUsageSummary
import org.sheprd.remote.BuildConfig
import org.sheprd.remote.MainActivity
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.FleetUiState
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.data.UserSettings
import org.sheprd.remote.SheprdApp
import org.sheprd.remote.push.PushUiState
import org.sheprd.remote.system.StoreReview
import org.sheprd.remote.ui.navigation.PushStackHost
import org.sheprd.remote.ui.components.ScrollToTopEffect
import org.sheprd.remote.ui.components.openStorePage
import org.sheprd.remote.ui.components.openWebLink
import org.sheprd.remote.ui.design.SettingsBannerCard
import org.sheprd.remote.ui.design.SettingsCardItem
import org.sheprd.remote.ui.design.SettingsExpressiveGroup
import org.sheprd.remote.ui.design.SettingsIconTile
import org.sheprd.remote.ui.design.SettingsItemPosition
import org.sheprd.remote.ui.design.SettingsNavRow
import org.sheprd.remote.ui.design.SettingsSectionHeader
import org.sheprd.remote.ui.design.SettingsStatusPill
import org.sheprd.remote.ui.design.SettingsSwitchRow
import org.sheprd.remote.ui.design.catalog.CatalogIcon
import org.sheprd.remote.ui.settings.vault.VaultSettingsPage
import org.sheprd.remote.vault.VaultPhase
import org.sheprd.remote.ui.theme.SheprdColors

enum class SettingsPage(val title: String) {
    HUB("Settings"),
    COMPUTERS("Computers"),
    FLEET("Fleet"),
    RELAYS("Relays"),
    GITHUB("GitHub"),
    PROVIDERS("Usage"),
    NOTIFICATIONS("Notifications"),
    CHATS("Chats & Shortcuts"),
    PROMPTS("Prompts"),
    VOICE("Voice"),
    TERMINAL_KEYS("Terminal Keys"),
    SOUNDS("Sounds & Haptics"),
    FONT("Font & Text Size"),
    PRIVACY("Privacy & Storage"),
    VAULT("Vault"),
    ;

    /** The page as agents name it (`control::phone::SettingsPage`); null for the hub and pages iOS lacks. */
    val agentPage: AgentSettingsPage?
        get() = when (this) {
            // The vault is not an agent-visible page: agents must not browse it.
            HUB, FONT, VAULT -> null
            COMPUTERS -> AgentSettingsPage.COMPUTERS
            FLEET -> AgentSettingsPage.FLEET
            RELAYS -> AgentSettingsPage.RELAYS
            GITHUB -> AgentSettingsPage.GITHUB
            PROVIDERS -> AgentSettingsPage.PROVIDERS
            NOTIFICATIONS -> AgentSettingsPage.NOTIFICATIONS
            CHATS, PROMPTS -> AgentSettingsPage.CHATS
            VOICE -> AgentSettingsPage.VOICE
            TERMINAL_KEYS -> AgentSettingsPage.TERMINAL_KEYS
            SOUNDS -> AgentSettingsPage.SOUNDS
            PRIVACY -> AgentSettingsPage.PRIVACY
        }

    companion object {
        /** The page showing [page]; iOS's nested delivery and desk-hold pages are on Notifications here, its text shortcuts on Chats. */
        fun of(page: AgentSettingsPage): SettingsPage = when (page) {
            AgentSettingsPage.CHATS, AgentSettingsPage.TEXT_SHORTCUTS -> CHATS
            AgentSettingsPage.COMPUTERS -> COMPUTERS
            AgentSettingsPage.DELIVERY, AgentSettingsPage.DESK_HOLD, AgentSettingsPage.NOTIFICATIONS -> NOTIFICATIONS
            AgentSettingsPage.FLEET -> FLEET
            AgentSettingsPage.GITHUB -> GITHUB
            AgentSettingsPage.PRIVACY -> PRIVACY
            AgentSettingsPage.PROVIDERS -> PROVIDERS
            AgentSettingsPage.RELAYS -> RELAYS
            AgentSettingsPage.SOUNDS -> SOUNDS
            AgentSettingsPage.TERMINAL_KEYS -> TERMINAL_KEYS
            AgentSettingsPage.VOICE -> VOICE
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(
    fleet: FleetController,
    activity: FragmentActivity?,
    initialPage: SettingsPage = SettingsPage.HUB,
    scrollToTopTrigger: Int = 0,
    onOpenPair: () -> Unit,
    onOpenDeployServer: () -> Unit = {},
    onOpenComputer: (String) -> Unit,
    onPageChange: (SettingsPage) -> Unit = {},
) {
    val state by fleet.state.collectAsState()
    val settings by fleet.settings.collectAsState()
    val pushUi by fleet.push.ui.collectAsState()
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val vault = remember(context) { SheprdApp.from(context).vault }
    val vaultState by vault.state.collectAsState()
    LaunchedEffect(vault) { vault.load() }
    var page by remember(initialPage) { mutableStateOf(initialPage) }
    val pageStates = rememberSaveableStateHolder()
    // The root view follows the page, for agents asking which is in front.
    LaunchedEffect(page) { onPageChange(page) }
    val providerEntries by ProviderUsageStore.entries.collectAsState()
    var hubNowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
    LaunchedEffect(Unit) {
        while (true) {
            val waitMs = 60_000L - (System.currentTimeMillis() % 60_000L)
            delay(waitMs.coerceAtLeast(1_000L))
            hubNowMs = System.currentTimeMillis()
        }
    }
    val providerOnlineKey = state.machines.joinToString(",") { "${it.computer.device}:${it.status}" } + ":${state.demoMode}"
    LaunchedEffect(providerOnlineKey) {
        if (ProviderUsageStore.needsInitialLoad(state.machines, state.demoMode)) {
            ProviderUsageStore.loadAll(fleet, forceRefresh = false)
            hubNowMs = System.currentTimeMillis()
        }
    }
    val providersSummary = remember(providerEntries, state.machines, hubNowMs) {
        ProviderUsageStore.summary(state.machines, hubNowMs)
    }
    var hubScrollTrigger by remember { mutableIntStateOf(0) }
    var lastRetap by remember { mutableIntStateOf(scrollToTopTrigger) }

    LaunchedEffect(scrollToTopTrigger) {
        if (scrollToTopTrigger != lastRetap) {
            lastRetap = scrollToTopTrigger
            if (page != SettingsPage.HUB) {
                page = SettingsPage.HUB
            } else {
                hubScrollTrigger++
            }
        }
    }

    fun update(transform: (UserSettings) -> UserSettings) {
        scope.launch { fleet.repository.updateSettings(transform) }
    }

    val notifPermLauncher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}

    val scrollBehavior = TopAppBarDefaults.pinnedScrollBehavior()

    Column(
        modifier = Modifier
            .fillMaxSize()
            .nestedScroll(scrollBehavior.nestedScrollConnection),
    ) {
        if (page != SettingsPage.HUB) {
            TopAppBar(
                title = {
                    Text(
                        text = page.title,
                        fontWeight = FontWeight.SemiBold,
                    )
                },
                navigationIcon = {
                    IconButton(onClick = { page = SettingsPage.HUB }) {
                        Icon(Icons.AutoMirrored.Rounded.ArrowBack, contentDescription = "Back")
                    }
                },
                scrollBehavior = scrollBehavior,
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = Color.Transparent,
                    scrolledContainerColor = MaterialTheme.colorScheme.surfaceContainer,
                ),
            )
        }

        // A page pushes over the hub like any stacked screen, and Back (or its
        // predictive gesture) returns to the hub.
        PushStackHost(
            stack = if (page == SettingsPage.HUB) listOf(SettingsPage.HUB) else listOf(SettingsPage.HUB, page),
            onPop = { page = SettingsPage.HUB },
            stateHolder = pageStates,
            stateKey = { it.name },
            label = "settings_page",
            modifier = Modifier
                .fillMaxSize()
                .then(if (page == SettingsPage.HUB) Modifier.statusBarsPadding() else Modifier),
        ) { activePage ->
            when (activePage) {
                SettingsPage.HUB -> SettingsHubPage(
                    state = state,
                    settings = settings,
                    pushUi = pushUi,
                    providersSummary = providersSummary,
                    scrollToTopTrigger = hubScrollTrigger,
                    onNavigate = { page = it },
                    onUpdate = ::update,
                    onOpenPair = onOpenPair,
                    onExitDemo = { fleet.exitDemo() },
                    vaultSummary = when (vaultState.phase) {
                        VaultPhase.Loading -> ""
                        VaultPhase.Absent -> "Not set up"
                        VaultPhase.Ready -> vaultState.file.entries.size.let { if (it == 1) "1 secret" else "$it secrets" }
                        is VaultPhase.Invalidated -> "Needs reset"
                        is VaultPhase.Broken -> "Can't be read"
                    },
                )

                SettingsPage.COMPUTERS -> ComputersSettingsPage(
                    machines = state.machines,
                    onOpenPair = onOpenPair,
                    onOpenDeployServer = onOpenDeployServer,
                    onOpenComputer = onOpenComputer,
                )

                SettingsPage.FLEET -> FleetSettingsPage(
                    fleetStatus = state.fleetStatus,
                    pairedCount = state.machines.size,
                    heldFingerprints = state.machines.mapTo(hashSetOf()) { it.computer.fingerprint.hex.lowercase() },
                    onJoinFleet = { fleet.joinFleet() },
                    onCancelJoin = { fleet.cancelFleetJoin() },
                    onLinkAllHosts = { fleet.linkFleetHosts() },
                    onLinkHost = { host -> fleet.linkFleetHosts(listOf(host)) },
                    onRefresh = { fleet.refreshFleet() },
                )

                SettingsPage.RELAYS -> RelaysSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                    onOpenDeployServer = onOpenDeployServer,
                )

                SettingsPage.GITHUB -> GitHubSettingsPage(
                    fleet = fleet,
                    machines = state.machines,
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.PROVIDERS -> UsagePage(
                    fleet = fleet,
                )

                SettingsPage.NOTIFICATIONS -> NotificationsSettingsPage(
                    fleet = fleet,
                    state = state,
                    settings = settings,
                    pushUi = pushUi,
                    onRequestPermission = { notifPermLauncher.launch(it) },
                    onUpdate = ::update,
                )

                SettingsPage.CHATS -> ChatsSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.PROMPTS -> PromptsSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.VOICE -> VoiceSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.TERMINAL_KEYS -> TerminalKeysSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.SOUNDS -> SoundsSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.FONT -> FontSettingsPage(
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.PRIVACY -> PrivacySettingsPage(
                    fleet = fleet,
                    activity = activity,
                    settings = settings,
                    onUpdate = ::update,
                )

                SettingsPage.VAULT -> VaultSettingsPage(
                    controller = vault,
                    activity = activity,
                    machines = state.machines,
                    appLockOn = settings.requireBiometricLock,
                )
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SettingsHubPage(
    state: FleetUiState,
    settings: UserSettings,
    pushUi: PushUiState,
    providersSummary: ProviderUsageSummary,
    scrollToTopTrigger: Int,
    onNavigate: (SettingsPage) -> Unit,
    onUpdate: ((UserSettings) -> UserSettings) -> Unit,
    onOpenPair: () -> Unit,
    onExitDemo: () -> Unit,
    vaultSummary: String,
) {
    val context = LocalContext.current
    val listState = rememberLazyListState()
    ScrollToTopEffect(trigger = scrollToTopTrigger, listState = listState)
    val onlineCount = state.machines.count { it.presentedStatus == MachineLinkState.ONLINE }
    val pushError = if (settings.pushRelayEnabled) pushUi.lastError else null

    LazyColumn(
        state = listState,
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        if (pushError != null) {
            item(key = "push_alert") {
                SettingsBannerCard(
                    icon = Icons.Rounded.WarningAmber,
                    tint = SettingsAccents.Warning,
                    title = "Push relay attention needed",
                    body = pushError,
                    actionLabel = "Review Notifications",
                    onAction = { onNavigate(SettingsPage.NOTIFICATIONS) },
                )
                Spacer(Modifier.height(8.dp))
            }
        }

        if (state.demoMode) {
            item(key = "demo_banner") {
                SettingsBannerCard(
                    icon = Icons.Rounded.Science,
                    tint = MaterialTheme.colorScheme.tertiary,
                    title = "Demo Mode Active",
                    body = "Showing sample Studio and MacBook Air computers. Pair your own computer anytime.",
                    actionLabel = "Pair Computer",
                    onAction = onOpenPair,
                    secondaryActionLabel = "Exit Demo",
                    onSecondaryAction = onExitDemo,
                )
                Spacer(Modifier.height(8.dp))
            }
        }

        item(key = "sec_connection") {
            SettingsSectionHeader(title = "Connection")
            SettingsExpressiveGroup {
                SettingsNavRow(
                    icon = Icons.Rounded.Computer,
                    tint = SettingsAccents.Computers,
                    title = "Computers",
                    subtitle = SettingsFormatting.computersSummary(state.machines),
                    dotColor = when {
                        onlineCount > 0 -> SheprdColors.StatusIdle
                        state.machines.isNotEmpty() -> MaterialTheme.colorScheme.onSurfaceVariant
                        else -> null
                    },
                    position = SettingsItemPosition.FIRST,
                    onClick = { onNavigate(SettingsPage.COMPUTERS) },
                )
                SettingsNavRow(
                    icon = Icons.Rounded.Hub,
                    tint = SettingsAccents.Fleet,
                    title = "Fleet",
                    subtitle = state.fleetStatus.summary,
                    badgeText = when {
                        state.fleetStatus.offers.isNotEmpty() -> "+${state.fleetStatus.offers.size}"
                        !state.fleetStatus.admitted && !state.fleetStatus.pending && state.fleetStatus.joinableDevice != null -> "Join"
                        else -> null
                    },
                    badgeColor = SettingsAccents.Fleet,
                    position = SettingsItemPosition.MIDDLE,
                    onClick = { onNavigate(SettingsPage.FLEET) },
                )
                SettingsNavRow(
                    icon = Icons.Rounded.Router,
                    tint = SettingsAccents.Relays,
                    title = "Relays",
                    subtitle = SettingsFormatting.relaysSummary(settings),
                    position = SettingsItemPosition.MIDDLE,
                    onClick = { onNavigate(SettingsPage.RELAYS) },
                )
                val lentHost = remember(state.machines, settings.githubHost) {
                    val target = settings.githubHost.ifBlank { "github.com" }
                    state.machines.firstNotNullOfOrNull { m ->
                        val acct = m.home?.githubHosts.orEmpty().firstOrNull { it.host.equals(target, ignoreCase = true) }
                        if (acct != null) m.computer.name to acct.login else null
                    }
                }
                val ghSubtitle = when {
                    settings.githubToken.isNotBlank() -> SettingsFormatting.githubSummary(settings)
                    lentHost != null && !lentHost.second.isNullOrBlank() -> "Using @${lentHost.second} from ${lentHost.first}"
                    lentHost != null -> "Leased from ${lentHost.first}"
                    else -> "Not connected"
                }
                SettingsNavRow(
                    icon = Icons.Rounded.Code,
                    tint = SettingsAccents.GitHub,
                    title = "GitHub",
                    subtitle = ghSubtitle,
                    position = SettingsItemPosition.MIDDLE,
                    onClick = { onNavigate(SettingsPage.GITHUB) },
                )
                val providersSubtitle = when {
                    providersSummary.connected == 1 -> "1 connected"
                    providersSummary.connected > 1 -> "${providersSummary.connected} connected"
                    else -> "Cost, tokens, and plan limits"
                }
                SettingsNavRow(
                    icon = Icons.Rounded.DataUsage,
                    tint = SettingsAccents.GitHub,
                    title = "Usage",
                    subtitle = providersSubtitle,
                    badgeText = if (providersSummary.overusing > 0) "${providersSummary.overusing} overusing" else null,
                    badgeColor = SettingsAccents.Warning,
                    position = SettingsItemPosition.LAST,
                    onClick = { onNavigate(SettingsPage.PROVIDERS) },
                )
            }
        }

        item(key = "sec_experience") {
            SettingsSectionHeader(title = "Experience")
            SettingsExpressiveGroup {
                SettingsNavRow(
                    icon = Icons.Rounded.Notifications,
                    tint = SettingsAccents.Notifications,
                    title = "Notifications",
                    subtitle = SettingsFormatting.notificationsSummary(settings),
                    badgeText = if (pushError != null) "Issue" else null,
                    badgeColor = SettingsAccents.Warning,
                    position = SettingsItemPosition.FIRST,
                    onClick = { onNavigate(SettingsPage.NOTIFICATIONS) },
                )
                SettingsNavRow(
                    icon = Icons.Rounded.ChatBubbleOutline,
                    tint = SettingsAccents.Chats,
                    title = "Chats & Shortcuts",
                    subtitle = SettingsFormatting.chatsSummary(settings),
                    position = SettingsItemPosition.MIDDLE,
                    onClick = { onNavigate(SettingsPage.CHATS) },
                )
                SettingsNavRow(
                    icon = Icons.Rounded.EditNote,
                    tint = SettingsAccents.Chats,
                    title = "Prompts",
                    subtitle = if (settings.shortcuts.hasCustomIssuePrompt) "Custom issue prompt" else "Default issue prompt",
                    position = SettingsItemPosition.MIDDLE,
                    onClick = { onNavigate(SettingsPage.PROMPTS) },
                )
                SettingsNavRow(
                    icon = Icons.Rounded.GraphicEq,
                    tint = SettingsAccents.Voice,
                    title = "Voice",
                    subtitle = settings.speechAccount.provider.title,
                    position = SettingsItemPosition.MIDDLE,
                    onClick = { onNavigate(SettingsPage.VOICE) },
                )
                SettingsNavRow(
                    icon = Icons.Rounded.Keyboard,
                    tint = SettingsAccents.TerminalKeys,
                    title = "Terminal Keys",
                    subtitle = "${settings.termKeys.top.size} top · ${settings.termKeys.bottom.size} bottom",
                    position = SettingsItemPosition.MIDDLE,
                    onClick = { onNavigate(SettingsPage.TERMINAL_KEYS) },
                )
                SettingsNavRow(
                    icon = Icons.AutoMirrored.Rounded.VolumeUp,
                    tint = SettingsAccents.Sounds,
                    title = "Sounds & Haptics",
                    subtitle = SettingsFormatting.soundsSummary(settings),
                    position = SettingsItemPosition.LAST,
                    onClick = { onNavigate(SettingsPage.SOUNDS) },
                )
            }
        }

        item(key = "sec_appearance") {
            SettingsSectionHeader(title = "Appearance")
            SettingsExpressiveGroup {
                SettingsCardItem(position = SettingsItemPosition.FIRST) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 14.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(14.dp),
                        ) {
                            SettingsIconTile(
                                icon = Icons.Rounded.Palette,
                                tint = MaterialTheme.colorScheme.primary,
                            )
                            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Text(
                                    text = "Theme",
                                    style = MaterialTheme.typography.bodyLarge,
                                    fontWeight = FontWeight.Medium,
                                )
                                Text(
                                    text = "Terminals always stay dark",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                        SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                            val entries = AppAppearance.entries
                            entries.forEachIndexed { idx, app ->
                                val modeIcon = when (app) {
                                    AppAppearance.SYSTEM -> Icons.Rounded.BrightnessAuto
                                    AppAppearance.LIGHT -> Icons.Rounded.LightMode
                                    AppAppearance.DARK -> Icons.Rounded.DarkMode
                                }
                                SegmentedButton(
                                    selected = settings.appearance == app,
                                    onClick = { onUpdate { it.copy(appearance = app) } },
                                    shape = SegmentedButtonDefaults.itemShape(idx, entries.size),
                                    icon = {
                                        Icon(
                                            imageVector = modeIcon,
                                            contentDescription = null,
                                            modifier = Modifier.size(16.dp),
                                        )
                                    },
                                    label = {
                                        Text(
                                            text = app.title,
                                            maxLines = 1,
                                            softWrap = false,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                    },
                                )
                            }
                        }
                    }
                }

                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    SettingsSwitchRow(
                        icon = Icons.Rounded.AutoAwesome,
                        tint = MaterialTheme.colorScheme.tertiary,
                        title = "Use Wallpaper Colors",
                        subtitle = "Replaces Sheprd's colors with ones from your wallpaper.",
                        checked = settings.dynamicColor,
                        position = SettingsItemPosition.MIDDLE,
                        onCheckedChange = { on -> onUpdate { it.copy(dynamicColor = on) } },
                    )
                }

                SettingsNavRow(
                    icon = Icons.Rounded.TextFields,
                    tint = SettingsAccents.Font,
                    title = "Font & Text Size",
                    subtitle = SettingsFormatting.fontSummary(settings),
                    badgeText = if (settings.appFont.isMonospace) "Mono" else null,
                    badgeColor = SettingsAccents.Font,
                    position = SettingsItemPosition.MIDDLE,
                    onClick = { onNavigate(SettingsPage.FONT) },
                )

                SettingsCardItem(position = SettingsItemPosition.LAST) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 14.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp),
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(14.dp),
                        ) {
                            SettingsIconTile(
                                icon = Icons.Rounded.OpenInBrowser,
                                tint = SettingsAccents.Links,
                            )
                            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                Text(
                                    text = "Open Links In",
                                    style = MaterialTheme.typography.bodyLarge,
                                    fontWeight = FontWeight.Medium,
                                )
                                Text(
                                    text = settings.linkOpening.title,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                        SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                            val choices = LinkOpening.entries
                            choices.forEachIndexed { idx, lo ->
                                val shortLabel = when (lo) {
                                    LinkOpening.IN_APP -> "In-App"
                                    LinkOpening.SYSTEM -> "Browser"
                                }
                                SegmentedButton(
                                    selected = settings.linkOpening == lo,
                                    onClick = { onUpdate { it.copy(linkOpening = lo) } },
                                    shape = SegmentedButtonDefaults.itemShape(idx, choices.size),
                                    label = { Text(shortLabel, maxLines = 1) },
                                )
                            }
                        }
                    }
                }
            }
        }

        if (BuildConfig.DEBUG) {
            item(key = "sec_debug_catalog") {
                SettingsSectionHeader(title = "Debug")
                SettingsExpressiveGroup {
                    SettingsNavRow(
                        icon = CatalogIcon,
                        tint = MaterialTheme.colorScheme.primary,
                        title = "Design Catalog",
                        subtitle = "Every design component and specimen screen",
                        position = SettingsItemPosition.SINGLE,
                        onClick = {
                            context.startActivity(
                                Intent(context, MainActivity::class.java)
                                    .putExtra(MainActivity.EXTRA_CATALOG, true)
                                    .addFlags(Intent.FLAG_ACTIVITY_SINGLE_TOP),
                            )
                        },
                    )
                }
            }
        }

        item(key = "sec_feedback") {
            SettingsSectionHeader(title = "Feedback")
            SettingsExpressiveGroup {
                // Google Play only takes ratings for an app it installed.
                if (StoreReview.AVAILABLE) {
                    SettingsNavRow(
                        icon = Icons.Rounded.Star,
                        tint = SettingsAccents.Warning,
                        title = "Rate Sheprd",
                        subtitle = "Google Play",
                        position = SettingsItemPosition.FIRST,
                        onClick = { openStorePage(context) },
                    )
                }
                SettingsNavRow(
                    icon = Icons.Rounded.BugReport,
                    tint = SettingsAccents.Chats,
                    title = "Report a Problem",
                    subtitle = "Opens a public GitHub issue",
                    position = if (StoreReview.AVAILABLE) SettingsItemPosition.LAST else SettingsItemPosition.SINGLE,
                    onClick = {
                        val url = AppFeedback.issueUrl(BuildConfig.VERSION_NAME, "Android ${Build.VERSION.RELEASE}")
                        openWebLink(context, url, settings.linkOpening)
                    },
                )
            }
        }

        item(key = "sec_privacy_about") {
            SettingsSectionHeader(title = "Security & About")
            SettingsExpressiveGroup {
                SettingsNavRow(
                    icon = Icons.Rounded.Lock,
                    tint = SettingsAccents.Privacy,
                    title = "Privacy & Storage",
                    subtitle = SettingsFormatting.privacySummary(settings),
                    badgeText = if (settings.requireBiometricLock) "Locked" else null,
                    badgeColor = SheprdColors.StatusIdle,
                    position = SettingsItemPosition.FIRST,
                    onClick = { onNavigate(SettingsPage.PRIVACY) },
                )
                SettingsNavRow(
                    icon = Icons.Rounded.Key,
                    tint = SettingsAccents.Privacy,
                    title = "Vault",
                    subtitle = vaultSummary,
                    position = SettingsItemPosition.MIDDLE,
                    onClick = { onNavigate(SettingsPage.VAULT) },
                )
                SettingsCardItem(position = SettingsItemPosition.LAST) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 16.dp, vertical = 13.dp),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        SettingsIconTile(
                            icon = Icons.Rounded.Info,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Column(
                            modifier = Modifier.weight(1f),
                            verticalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            Text(
                                text = "Sheprd for Android",
                                style = MaterialTheme.typography.bodyLarge,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = "Version ${BuildConfig.VERSION_NAME}",
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        SettingsStatusPill(
                            text = "v${BuildConfig.VERSION_NAME}",
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            monospace = true,
                        )
                    }
                }
            }
        }

        item(key = "bottom_spacer") {
            Spacer(Modifier.height(32.dp))
        }
    }
}
