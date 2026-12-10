package org.sheprd.remote.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.sheprd.github.GitHubIssueSummary
import org.sheprd.github.GitHubPullSummary
import org.sheprd.model.ChangeScope
import org.sheprd.model.LibraryQuery
import org.sheprd.model.PaneKey
import org.sheprd.model.WorkspaceKey
import org.sheprd.remote.ui.settings.SettingsPage

/** A screen pushed over the tabs. Serializable so the stack survives configuration changes. */
@Serializable
sealed class DetailRoute {
    @Serializable @SerialName("chat")
    data class Chat(val key: PaneKey, val title: String) : DetailRoute()

    @Serializable @SerialName("term")
    data class Term(val key: PaneKey, val title: String) : DetailRoute()

    @Serializable @SerialName("workspace")
    data class Workspace(val key: WorkspaceKey) : DetailRoute()

    @Serializable @SerialName("changes")
    data class Changes(val key: WorkspaceKey) : DetailRoute()

    /** One file's diff, pushed over [Changes] so Back returns to the file list. */
    @Serializable @SerialName("diff")
    data class Diff(val key: WorkspaceKey, val path: String, val scope: ChangeScope) : DetailRoute()

    @Serializable @SerialName("computer")
    data class Computer(val device: String) : DetailRoute()

    @Serializable @SerialName("pull")
    data class PullRequest(val pr: GitHubPullSummary) : DetailRoute()

    @Serializable @SerialName("issue")
    data class Issue(val issue: GitHubIssueSummary) : DetailRoute()

    /** What was sent in every computer's chats, opened on [query]. */
    @Serializable @SerialName("library")
    data class Library(val query: LibraryQuery) : DetailRoute()
}

/** One screen in the detail stack; [id] tells two pushes of the same route apart. */
@Serializable
data class DetailEntry(val id: Long, val route: DetailRoute) {
    /** The key its saved UI state is kept under. */
    val stateKey: String get() = "detail:$id"
}

/**
 * The root screen's navigation: the selected tab, the detail stack over it, and
 * which sheets are open. It is plain snapshot state, saved through [Saver] so a
 * rotation, an appearance change, or process death brings the person back to the
 * same screen.
 */
class RootNavigation private constructor(saved: Saved) {
    var tab by mutableStateOf(saved.tab)
        private set
    var settingsPage by mutableStateOf(saved.settingsPage)
    var entries by mutableStateOf(saved.entries)
        private set
    private var nextId = saved.nextId

    var showPair by mutableStateOf(saved.showPair)
    var showDeployServer by mutableStateOf(saved.showDeployServer)
    var showVoice by mutableStateOf(saved.showVoice)
    var newWorkspaceTarget by mutableStateOf(saved.newWorkspace?.let { it.device to it.folder })
    var newProjectDevice by mutableStateOf(saved.newProjectDevice)

    constructor() : this(Saved())

    val front: DetailRoute? get() = entries.lastOrNull()?.route

    fun push(route: DetailRoute) {
        entries = entries + DetailEntry(nextId++, route)
    }

    /** Replaces the whole stack with [route], as the split layout's detail pane does. */
    fun replace(route: DetailRoute) {
        entries = listOf(DetailEntry(nextId++, route))
    }

    fun pop(): Boolean {
        if (entries.isEmpty()) return false
        entries = entries.dropLast(1)
        return true
    }

    /** A tab at its root, closing what was pushed over the previous one. */
    fun showTab(target: RootTab) {
        entries = emptyList()
        tab = target
    }

    /**
     * Selects a tab from the bar. Returns true when [target] was already selected,
     * which the tab treats as a request to scroll to its top.
     */
    fun selectTab(target: RootTab): Boolean {
        if (tab == target) return true
        tab = target
        if (target != RootTab.SETTINGS) settingsPage = SettingsPage.HUB
        return false
    }

    /** Whether Back has somewhere to go inside the app before leaving it. */
    val canGoBack: Boolean get() = entries.isNotEmpty() || tab != RootTab.HOME

    /**
     * Back: pops the detail stack, then returns a tab other than Home to Home, as
     * Android apps with a bottom bar do. Returns false when Back should leave the app.
     */
    fun back(): Boolean = when {
        pop() -> true
        tab != RootTab.HOME -> { selectTab(RootTab.HOME); true }
        else -> false
    }

    private fun saved() = Saved(
        tab = tab,
        settingsPage = settingsPage,
        entries = entries,
        nextId = nextId,
        showPair = showPair,
        showDeployServer = showDeployServer,
        showVoice = showVoice,
        newWorkspace = newWorkspaceTarget?.let { (device, folder) -> NewWorkspaceTarget(device, folder) },
        newProjectDevice = newProjectDevice,
    )

    @Serializable
    private data class NewWorkspaceTarget(val device: String?, val folder: String?)

    @Serializable
    private data class Saved(
        val tab: RootTab = RootTab.HOME,
        val settingsPage: SettingsPage = SettingsPage.HUB,
        val entries: List<DetailEntry> = emptyList(),
        val nextId: Long = 0,
        val showPair: Boolean = false,
        val showDeployServer: Boolean = false,
        val showVoice: Boolean = false,
        val newWorkspace: NewWorkspaceTarget? = null,
        val newProjectDevice: String? = null,
    )

    companion object {
        private val json = Json { ignoreUnknownKeys = true }

        /** Saves as JSON; state from an older build that no longer decodes starts at Home. */
        val Saver: Saver<RootNavigation, String> = Saver(
            save = { json.encodeToString(Saved.serializer(), it.saved()) },
            restore = { raw ->
                try {
                    RootNavigation(json.decodeFromString(Saved.serializer(), raw))
                } catch (_: IllegalArgumentException) {
                    // SerializationException is an IllegalArgumentException.
                    RootNavigation()
                }
            },
        )
    }
}

@Composable
fun rememberRootNavigation(): RootNavigation =
    rememberSaveable(saver = RootNavigation.Saver) { RootNavigation() }
