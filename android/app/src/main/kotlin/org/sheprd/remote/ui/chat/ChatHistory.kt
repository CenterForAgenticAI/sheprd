package org.sheprd.remote.ui.chat

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.sheprd.model.ChatHistory
import org.sheprd.model.ChatHistoryPage
import org.sheprd.model.Entry
import org.sheprd.model.FirstPrompt
import org.sheprd.model.PaneKey
import org.sheprd.model.ParentJump
import org.sheprd.model.Roles
import org.sheprd.model.SessionInfo
import org.sheprd.model.Transcript
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.net.RemoteStatusException
import org.sheprd.remote.ui.design.ButtonRole
import org.sheprd.remote.ui.design.SheprdButton

internal class EarlierMessages(initial: ChatHistory = ChatHistory(), resume: Boolean = false) {
    var history by mutableStateOf(initial)
    var manualLoading by mutableStateOf(resume)
}

private class HistoryWindow {
    var live: List<Entry> = emptyList()
    var earlier: EarlierMessages? = null
}

/** Scope the prefix and any outstanding requests to the live window they join. */
@Composable
internal fun rememberEarlierMessages(
    key: PaneKey,
    epoch: String?,
    live: Transcript?,
    promptsOnly: Boolean = false,
    enabled: Boolean = true,
    fetch: suspend (epoch: String, before: Long) -> ChatHistoryPage,
): EarlierMessages? {
    val first = live?.takeIf { it.truncated }?.entries?.firstOrNull()?.id ?: return null
    if (epoch == null) return null
    val window = remember(key, epoch) { HistoryWindow() }
    val earlier = remember(window, first) {
        val prior = window.earlier
        if (prior == null || (!prior.manualLoading && prior.history == ChatHistory())) {
            EarlierMessages()
        } else {
            prior.history.aligned(window.live, first)?.let { EarlierMessages(it, prior.manualLoading) }
                ?: EarlierMessages()
        }
    }
    SideEffect {
        window.live = live.entries
        window.earlier = earlier
        if (promptsOnly) earlier.manualLoading = false
    }
    if (promptsOnly && enabled && earlier.history.failure == null) {
        // Toggling off, disconnecting or replacing the window cancels the scan.
        LaunchedEffect(earlier) {
            while (earlier.history.endFor(true) == null) {
                earlier.history = earlier.history.loadPage(first) { before -> fetch(epoch, before) }
                if (earlier.history.failure != null) break
            }
        }
    } else if (!promptsOnly && earlier.manualLoading) {
        LaunchedEffect(earlier) {
            earlier.history = earlier.history.loadToPrompt(first) { before ->
                fetch(epoch, before)
            }
            earlier.manualLoading = false
        }
    }
    return earlier
}

/**
 * What the chat was started with. A transcript that reaches back to it has it; for a longer one
 * [fetch] asks the computer, once per [epoch]. Null until known: older computers cannot say.
 */
@Composable
internal fun rememberFirstPrompt(
    key: PaneKey,
    epoch: String?,
    live: Transcript?,
    enabled: Boolean,
    fetch: suspend (epoch: String) -> FirstPrompt?,
): FirstPrompt? {
    var known by remember(key, epoch) { mutableStateOf<FirstPrompt?>(null) }
    val held = remember(live?.truncated, live?.entries) { live?.let(FirstPrompt::of) }
    // Kept for when the live window moves past it.
    SideEffect { if (held != null && known != held) known = held }
    if (enabled && epoch != null && live?.truncated == true && known == null) {
        LaunchedEffect(key, epoch) {
            known = try {
                fetch(epoch)
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (_: Exception) {
                // The title stays as it was; nothing asked for this.
                null
            }
        }
    }
    return held ?: known
}

internal suspend fun FleetController.firstPrompt(key: PaneKey, epoch: String): FirstPrompt? {
    val (client, token) = sessionFor(key.device)
    return client.firstPrompt(key.pane, token, epoch)
}

internal suspend fun FleetController.earlierPage(key: PaneKey, epoch: String, before: Long): ChatHistoryPage {
    val (client, token) = sessionFor(key.device)
    return try {
        client.chatHistory(key.pane, token, epoch, before)
    } catch (failure: RemoteStatusException) {
        if (failure.statusCode != 404) throw failure
        error("Update Sheprd on the computer to load older messages.")
    }
}

@Composable
internal fun EarlierMessages.Header(enabled: Boolean, promptsOnly: Boolean = false) {
    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        when (history.endFor(promptsOnly)) {
            ChatHistory.End.COMPLETE -> Unit
            ChatHistory.End.TRIMMED -> Text("Older messages are no longer available.", style = MaterialTheme.typography.bodySmall)
            ChatHistory.End.LIMIT -> Text("Open this chat on the computer to read further back.", style = MaterialTheme.typography.bodySmall)
            null -> {
                if (promptsOnly && history.failure == null) {
                    if (enabled) LinearProgressIndicator()
                    Text(if (enabled) "Loading older prompts…" else "Reconnect to load older prompts.")
                    return@Column
                }
                if (manualLoading) LinearProgressIndicator()
                else history.failure?.let { Text(it, color = MaterialTheme.colorScheme.error) }
                SheprdButton(
                    text = when {
                        manualLoading -> "Loading earlier messages…"
                        history.failure != null -> "Try again"
                        else -> "Load earlier messages"
                    },
                    onClick = {
                        // Clearing a failure re-enables the automatic scan only while filtered.
                        history = history.copy(failure = null)
                        manualLoading = !promptsOnly
                    },
                    enabled = enabled && !manualLoading,
                    role = ButtonRole.SECONDARY,
                    icon = Icons.Rounded.ArrowUpward,
                )
            }
        }
    }
}

internal sealed interface ParentTarget {
    data class Expand(val turnId: Long) : ParentTarget
    data class Row(val index: Int) : ParentTarget
}

/** Use display IDs throughout, including entries hidden in folded updates. */
internal fun ParentJump.target(key: PaneKey, session: SessionInfo?, rows: List<ChatListItem>): ParentTarget? {
    val entry = displayEntry(key, session) ?: return null
    var lastBlock = -1
    rows.forEachIndexed { index, row ->
        when (row) {
            is ChatListItem.Update -> if (entry in row.line.folded) return ParentTarget.Expand(row.turnId)
            is ChatListItem.Prompt -> if (row.turnId == entry) return ParentTarget.Row(index)
            is ChatListItem.TurnFooter -> if (row.point?.through == entry) return ParentTarget.Row(index)
            is ChatListItem.MarkdownRow -> if (row.point?.through == entry) lastBlock = index
            else -> Unit
        }
    }
    // An update's turn can omit its footer.
    return if (lastBlock >= 0) ParentTarget.Row(lastBlock) else null
}

private data class RenderedRows(
    val items: List<ChatListItem> = emptyList(),
    val oldest: Long? = null,
    val jump: ParentJump? = null,
    val target: ParentTarget? = null,
)

@Composable
internal fun rememberChatRows(
    fleet: FleetController,
    key: PaneKey,
    listState: LazyListState,
    displayed: List<Entry>,
    promptsOnly: Boolean,
    oldest: Long?,
    headerCount: Int,
    openedRuns: MutableState<Set<Long>>,
    session: SessionInfo?,
    roles: Roles? = null,
): List<ChatListItem> {
    // Split turns and parse Markdown blocks off the UI thread so streaming multi-MB transcripts
    // never block frames, and flatten into per-block LazyColumn items for silky 120Hz scrolling.
    val rendered by produceState(
        RenderedRows(), key, displayed, promptsOnly, oldest, openedRuns.value, roles, session?.restoredEntries,
    ) {
        val opened = openedRuns.value
        val jump = fleet.parentJump
        value = withContext(Dispatchers.Default) {
            val rows = flattenChatTurns(displayed, promptsOnly, opened, roles) { AutomaticUpdates.of(it.text)?.digest }
            RenderedRows(rows, oldest, jump, jump?.target(key, session, rows))
        }
    }
    val (flatItems, oldestLoaded, jump, destination) = rendered
    var lastLoaded by remember(key) { mutableStateOf<Long?>(null) }
    var jumpedInitially by remember(key) { mutableStateOf(false) }

    LaunchedEffect(key, flatItems.size, oldestLoaded, destination) {
        val prepended = oldestLoaded != null && oldestLoaded != lastLoaded
        lastLoaded = oldestLoaded
        // A history page or an expanded run can supply a pending jump.
        if (jump != null && fleet.parentJump === jump) {
            when (destination) {
                is ParentTarget.Expand -> {
                    openedRuns.value += destination.turnId
                    return@LaunchedEffect
                }
                is ParentTarget.Row -> {
                    jumpedInitially = true
                    listState.scrollToItem(headerCount + (destination.index - 1).coerceAtLeast(0))
                    if (fleet.parentJump === jump) fleet.parentJump = null
                    return@LaunchedEffect
                }
                null -> Unit
            }
        }
        // Other prepends are reading history, even near the live tail.
        if (prepended) {
            jumpedInitially = true
            return@LaunchedEffect
        }
        if (flatItems.isNotEmpty()) {
            val target = (listState.layoutInfo.totalItemsCount - 1).coerceAtLeast(flatItems.lastIndex + headerCount)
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
    return flatItems
}
