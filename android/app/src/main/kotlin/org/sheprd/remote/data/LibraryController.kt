package org.sheprd.remote.data

import java.io.File
import java.io.IOException
import java.net.URLEncoder
import java.util.concurrent.ConcurrentHashMap
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerializationException
import org.sheprd.model.DemoData
import org.sheprd.model.DemoLibrary
import org.sheprd.model.LibraryAnswer
import org.sheprd.model.LibraryCursor
import org.sheprd.model.LibraryItem
import org.sheprd.model.LibraryKind
import org.sheprd.model.LibraryListing
import org.sheprd.model.LibraryPlaces
import org.sheprd.model.LibraryPurgeAge
import org.sheprd.model.LibraryPurgeAnswer
import org.sheprd.model.LibraryPurgePlan
import org.sheprd.model.LibraryPurged
import org.sheprd.model.LibraryQuery
import org.sheprd.model.PaneKey
import org.sheprd.model.SheprdJson

/**
 * The Library over every paired computer: its listings, the files of its
 * items, and purging. Listings stay in memory, so going back to one shows
 * it as it was left, and the first page of each kind stays on the phone.
 */
class LibraryController internal constructor(private val fleet: FleetController, private val scope: CoroutineScope) {
    private val dir: File get() = fleet.repository.libraryCacheDir

    /** The previews and files of the items. */
    val files = LibraryFiles(fleet, this)

    /** Each computer's own Library host id, as its listings name it. */
    private val hostIds = ConcurrentHashMap<String, String>()

    private val source = object : LibrarySource {
        override fun computers(): List<LibrarySource.Computer> = fleet.state.value.machines.map { machine ->
            LibrarySource.Computer(
                machine.computer.device,
                machine.computer.name,
                reachable = machine.status != MachineLinkState.OFFLINE && machine.status != MachineLinkState.REVOKED,
            )
        }

        override suspend fun page(device: String, query: LibraryQuery, before: LibraryCursor?, limit: Int): LibraryListing {
            if (DemoData.owns(device)) return DemoLibrary.listing(device, query).also { learn(device, it) }
            val (client, bearer) = fleet.sessionFor(device)
            return client.library(query, before, limit, bearer).also { learn(device, it) }
        }

        override suspend fun kept(device: String, kind: LibraryKind?): LibraryListing? = withContext(Dispatchers.IO) {
            try {
                SheprdJson.decodeFromString(LibraryListing.serializer(), pageFile(device, kind).readText()).also { learn(device, it) }
            } catch (_: IOException) {
                null
            } catch (_: SerializationException) {
                // Kept by another build.
                null
            }
        }

        override suspend fun keep(device: String, kind: LibraryKind?, listing: LibraryListing) {
            if (DemoData.owns(device)) return
            withContext(Dispatchers.IO) {
                val file = pageFile(device, kind)
                try {
                    file.parentFile?.mkdirs()
                    file.writeText(SheprdJson.encodeToString(LibraryListing.serializer(), listing))
                } catch (_: IOException) {
                    // Without room for it the Library only opens slower.
                }
            }
        }
    }

    private fun learn(device: String, listing: LibraryListing) {
        listing.here?.let { hostIds[device] = it.id }
    }

    private val feeds = object : LinkedHashMap<LibraryQuery, LibraryFeed>(16, 0.75f, true) {
        override fun removeEldestEntry(eldest: Map.Entry<LibraryQuery, LibraryFeed>): Boolean = size > MAX_FEEDS
    }

    internal fun feed(query: LibraryQuery): LibraryFeed =
        synchronized(feeds) { feeds.getOrPut(query) { LibraryFeed(query, source, scope) } }

    /** The paired computers as Library items name them, with the chats they list now. */
    internal fun places(machines: List<MachineState> = fleet.state.value.machines): List<LibraryPlaces.Place> = machines.map { machine ->
        LibraryPlaces.Place(
            device = machine.computer.device,
            names = listOfNotNull(machine.home?.computer, machine.computer.name),
            panes = machine.home?.workspaces.orEmpty().flatMapTo(HashSet()) { workspace ->
                workspace.chats.map { it.pane } + workspace.terminals.filter { it.agent != null }.mapNotNull { it.agentPane?.pane }
            },
            hostId = hostIds[machine.computer.device],
        )
    }

    /** How the app opens the item's chat: in the chat screen, or as the terminal its agent runs in. Null once it is closed. */
    internal fun chat(item: LibraryItem): OpenChat? {
        val state = fleet.state.value
        val key = LibraryPlaces.chat(item, places(state.machines)) ?: return null
        state.chatItems.firstOrNull { it.key == key }?.let { return OpenChat(key, it.chat.title, terminal = false) }
        val terminal = state.agentTerminals.firstOrNull { it.computer.device == key.device && it.paneId == key.pane } ?: return null
        return OpenChat(key, terminal.title, terminal = !terminal.opensAsChat)
    }

    data class OpenChat(val key: PaneKey, val title: String, val terminal: Boolean)

    /** The computers a purge asks, each with its answer still to come. */
    fun purgePlan(): LibraryPurgePlan =
        LibraryPurgePlan(fleet.state.value.machines.map { LibraryPurgePlan.Computer(it.computer.device, it.computer.name) })

    /**
     * Asks every computer of [plan] to purge what was sent before [before],
     * or with [dryRun] only to size it, giving each answer as it comes.
     */
    suspend fun purge(
        plan: LibraryPurgePlan,
        before: Long,
        dryRun: Boolean,
        onAnswer: (device: String, answer: LibraryPurgeAnswer) -> Unit,
    ) = coroutineScope {
        val reachable = source.computers().filter { it.reachable }.mapTo(HashSet()) { it.device }
        plan.computers.map { computer ->
            async {
                val answer = if (computer.device in reachable) purge(computer.device, before, dryRun) else LibraryPurgeAnswer.Kept
                onAnswer(computer.device, answer)
            }
        }.awaitAll()
        if (!dryRun) {
            withContext(Dispatchers.IO) { files.clearFiles() }
            synchronized(feeds) { feeds.values.toList() }.forEach { it.refresh(force = true) }
        }
    }

    private suspend fun purge(device: String, before: Long, dryRun: Boolean): LibraryPurgeAnswer {
        if (DemoData.owns(device)) {
            return if (dryRun) LibraryPurgeAnswer.Sized(DemoLibrary.purgeable(device, before)) else LibraryPurgeAnswer.Kept
        }
        return try {
            val (client, bearer) = fleet.sessionFor(device)
            LibraryPurgeAnswer.Sized(client.purgeLibrary(before, dryRun, bearer))
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            // A computer without a Library has nothing to purge.
            if (LibraryFeed.answerFor(e) == LibraryAnswer.Outdated) LibraryPurgeAnswer.Sized(LibraryPurged()) else LibraryPurgeAnswer.Kept
        }
    }

    /** Drops what the phone kept of a forgotten computer. */
    internal fun forget(device: String) {
        synchronized(feeds) { feeds.clear() }
        hostIds.remove(device)
        scope.launch(Dispatchers.IO) {
            (LibraryKind.entries + null).forEach { pageFile(device, it).delete() }
            files.clearAll()
        }
    }

    /** Drops everything read so far; the phone's copies go with the app's cache. */
    internal fun clear() {
        synchronized(feeds) { feeds.clear() }
    }

    /** A device id is the computer's to choose, so it is encoded and never the whole name. */
    private fun pageFile(device: String, kind: LibraryKind?): File =
        File(File(dir, "pages"), "${URLEncoder.encode(device, "UTF-8")}-${kind?.wire ?: "all"}.json")

    companion object {
        private const val MAX_FEEDS = 12

        /** When a purge of [age] chosen now draws the line. */
        fun purgeBefore(age: LibraryPurgeAge): Long = age.before(System.currentTimeMillis())
    }
}
