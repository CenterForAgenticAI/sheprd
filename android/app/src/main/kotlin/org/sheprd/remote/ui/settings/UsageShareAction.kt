package org.sheprd.remote.ui.settings

import android.content.Context
import android.graphics.BitmapFactory
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.sheprd.model.YouCardDesign
import org.sheprd.model.YouRange
import org.sheprd.remote.data.FleetController
import org.sheprd.remote.data.MachineLinkState
import org.sheprd.remote.ui.design.CardDesignOption
import org.sheprd.remote.ui.design.CardDesignPickerSheet
import org.sheprd.remote.ui.design.CardPreview

/** What the Usage screen's Share on X action reads: the You range and the You tab's computer. */
@Stable
class UsageShareSelection(youRange: YouRange = YouRange.DEFAULT, device: String? = null) {
    var youRange by mutableStateOf(youRange)

    /** The computer the You tab shows, or null before it was shown; the first online one is shared then. */
    var device by mutableStateOf(device)

    companion object {
        val Saver: Saver<UsageShareSelection, List<String>> = Saver(
            save = { listOf(it.youRange.wire, it.device.orEmpty()) },
            restore = { UsageShareSelection(YouRange.of(it[0]) ?: YouRange.DEFAULT, it.getOrNull(1)?.takeIf(String::isNotEmpty)) },
        )
    }
}

@Composable
fun rememberUsageShareSelection(): UsageShareSelection = rememberSaveable(saver = UsageShareSelection.Saver) { UsageShareSelection() }

private const val PREFS = "sheprd_usage_share"
private const val DESIGN_KEY = "card_design"

/** The card look last shared, or Classic the first time. */
private fun savedDesign(context: Context): YouCardDesign =
    YouCardDesign.of(context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(DESIGN_KEY, null)) ?: YouCardDesign.DEFAULT

private fun saveDesign(context: Context, design: YouCardDesign) {
    context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(DESIGN_KEY, design.wire).apply()
}

private fun YouCardDesign.option() = CardDesignOption(wire, label, blurb, aspectRatio)

/**
 * The Usage top bar's Share on X button, on every tab: opens the design
 * picker for the selected computer's You summary at the You range. Disabled
 * while no computer is online to draw the card.
 */
@Composable
fun UsageShareAction(fleet: FleetController, selection: UsageShareSelection) {
    val state by fleet.state.collectAsState()
    fun isOnline(status: MachineLinkState) = state.demoMode || status == MachineLinkState.ONLINE
    val machine = state.machines.firstOrNull { it.computer.device == selection.device }
        ?: state.machines.firstOrNull { isOnline(it.status) }
        ?: state.machines.firstOrNull()
    val enabled = machine != null && isOnline(machine.status)
    var open by rememberSaveable { mutableStateOf(false) }
    IconButton(onClick = { open = true }, enabled = enabled) {
        Icon(Icons.Rounded.Share, contentDescription = "Share on X")
    }
    if (open && machine != null) {
        UsageShareSheet(
            fleet = fleet,
            device = machine.computer.device,
            computerName = machine.computer.name,
            range = selection.youRange,
            onDismiss = { open = false },
        )
    }
}

/** A design's card: loading, its PNG and a smaller copy to preview, or why there is none. */
private sealed interface CardState {
    data object Loading : CardState

    class Ready(val bytes: ByteArray, val image: ImageBitmap) : CardState

    data class Failed(val failure: YouShareFailure) : CardState
}

/** Decodes a card at half size: plenty for a preview, a quarter of the memory. */
private suspend fun previewOf(bytes: ByteArray): ImageBitmap? = withContext(Dispatchers.Default) {
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, BitmapFactory.Options().apply { inSampleSize = 2 })?.asImageBitmap()
}

@Composable
private fun UsageShareSheet(fleet: FleetController, device: String, computerName: String, range: YouRange, onDismiss: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val entries by UsageYouStore.entries.collectAsState()
    val key = UsageYouKey(device, range)
    val entry = entries[key]
    var design by remember { mutableStateOf(savedDesign(context)) }
    val cards = remember(key) { mutableStateMapOf<YouCardDesign, CardState>() }
    var sharing by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }

    // The post text needs the summary: read it afresh on every open, so the text matches the card
    // drawn now and a summary read empty earlier does not keep Share disabled. Share waits for it.
    val refreshed = remember(key) { CompletableDeferred<Unit>() }
    LaunchedEffect(key) {
        UsageYouStore.load(fleet, key)
        UsageYouStore.entries.first { it[key]?.loading != true }
        refreshed.complete(Unit)
    }

    // One fetch per design at a time, shared by its preview and the Share button; a failed one is tried again.
    val fetches = remember(key) { mutableMapOf<YouCardDesign, Deferred<CardState>>() }
    fun cardAsync(of: YouCardDesign): Deferred<CardState> {
        fetches[of]?.takeIf { !it.isCompleted || cards[of] is CardState.Ready }?.let { return it }
        cards[of] = CardState.Loading
        return scope.async {
            val next = when (val result = fetchYouCard(context, fleet, device, range, of)) {
                is YouCardResult.Image -> previewOf(result.bytes)?.let { CardState.Ready(result.bytes, it) }
                    ?: CardState.Failed(YouShareFailure.Failed("The card could not be read"))
                is YouCardResult.Failure -> CardState.Failed(result.failure)
            }
            cards[of] = next
            next
        }.also { fetches[of] = it }
    }

    val tooOld = entry?.tooOld == true || cards.values.any { (it as? CardState.Failed)?.failure == YouShareFailure.TooOld }
    val empty = entry?.summary?.isEmpty == true
    val note = when {
        tooOld -> "Update Sheprd on $computerName to share your usage."
        failure != null -> failure
        empty -> "No prompts on $computerName in the last ${range.label} to share."
        entry?.error != null && entry.summary == null -> entry.error
        else -> null
    }

    CardDesignPickerSheet(
        title = "Share on X",
        subtitle = "Your last ${range.label} on $computerName",
        onDismiss = onDismiss,
        options = YouCardDesign.entries.map { it.option() },
        selectedId = design.wire,
        onSelect = { id -> YouCardDesign.of(id)?.let { design = it } },
        preview = { option ->
            when (val card = YouCardDesign.of(option.id)?.let { cards[it] }) {
                is CardState.Ready -> CardPreview.Ready(card.image)
                is CardState.Failed -> CardPreview.Unavailable(
                    when (val why = card.failure) {
                        YouShareFailure.TooOld -> "Update Sheprd on $computerName to draw this card."
                        is YouShareFailure.Failed -> why.message
                    },
                )
                else -> CardPreview.Loading
            }
        },
        onPreviewNeeded = { option ->
            val of = YouCardDesign.of(option.id)
            if (of != null && cards[of] == null) cardAsync(of)
        },
        onShare = {
            if (sharing) return@CardDesignPickerSheet
            sharing = true
            failure = null
            val chosen = design
            saveDesign(context, chosen)
            scope.launch {
                try {
                    refreshed.await()
                    var current = UsageYouStore.entries.value[key]
                    if (current?.summary == null || current.error != null) {
                        // The read on open failed: try once more rather than post older totals.
                        UsageYouStore.load(fleet, key)
                        current = UsageYouStore.entries.first { it[key]?.loading != true }[key]
                    }
                    val summary = current?.summary?.takeIf { current.error == null }
                    if (summary == null) {
                        failure = "Couldn't share: your usage could not be read."
                        return@launch
                    }
                    when (val card = cardAsync(chosen).await()) {
                        is CardState.Ready -> when (val why = shareYouCard(context, card.bytes, range, chosen, summary)) {
                            null -> onDismiss()
                            YouShareFailure.TooOld -> Unit
                            is YouShareFailure.Failed -> failure = "Couldn't share: ${why.message}"
                        }
                        is CardState.Failed -> (card.failure as? YouShareFailure.Failed)?.let { failure = "Couldn't share: ${it.message}" }
                        CardState.Loading -> Unit
                    }
                } finally {
                    sharing = false
                }
            }
        },
        shareEnabled = !tooOld && !empty,
        sharing = sharing,
        note = note,
        noteIsWarning = failure != null || (entry?.error != null && entry.summary == null),
    )
}
