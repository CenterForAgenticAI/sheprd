package org.sheprd.remote.data

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import org.sheprd.model.Computer
import org.sheprd.model.ComputerTags
import org.sheprd.model.Home

/** The daemon and phone each keep the latest complete edit, including a cleared list.
 * Serialize decisions across UI edits, live homes and HTTP responses. Disk and network
 * work run on the fleet's IO scope. */
internal class ComputerTagSync(
    private val scope: CoroutineScope,
    private val state: MutableStateFlow<FleetUiState>,
    private val save: (Computer) -> Unit,
    private val send: suspend (String, Home.Tags) -> Home.Tags,
) {
    private val writes = OrderedRequests(scope)

    private class Offer(val tags: Home.Tags, val retry: Boolean) {
        var reconcile = false
        var waiting: Computer? = null
        var newestHome: Home.Tags? = null
    }

    private val sending = mutableMapOf<String, Offer>()

    private fun current(device: String) = state.value.machines.firstOrNull { it.computer.device == device }?.computer

    @Synchronized
    fun edit(device: String, change: (List<String>) -> List<String>) {
        val pc = current(device) ?: return
        val tags = ComputerTags.normalized(change(pc.tags))
        if (tags == pc.tags) return
        val edited = pc.copy(tags = tags, tagsUpdatedMs = maxOf(System.currentTimeMillis(), pc.tagsUpdatedMs + 1))
        apply(edited)
        if (!state.value.demoMode) offer(edited)
    }

    @Synchronized
    fun home(device: String, remote: Home.Tags) {
        val pc = current(device) ?: return
        if (state.value.demoMode) return
        // The daemon may clamp a fast phone clock. An apparently older home
        // can still be newer than the corrected timestamp in the pending reply.
        sending[device]?.let { offer ->
            if (remote.updatedMs > (offer.newestHome?.updatedMs ?: 0L)) {
                offer.newestHome = remote.copy(tags = ComputerTags.normalized(remote.tags))
            }
        }
        // Earlier Android builds stored local tags with timestamp zero. They beat
        // an untouched daemon, but any actual desktop edit takes precedence.
        when {
            remote.updatedMs > pc.tagsUpdatedMs -> apply(pc.adopt(remote))
            remote.updatedMs < pc.tagsUpdatedMs -> offer(pc)
            remote.updatedMs > 0L && remote.tags != pc.tags -> {
                // On equal timestamps the daemon keeps its stored value.
                val authoritative = pc.adopt(remote)
                if (pc != authoritative) apply(authoritative)
            }
            pc.tagsUpdatedMs == 0L && pc.tags.isNotEmpty() -> {
                val migrated = pc.copy(tags = ComputerTags.normalized(pc.tags), tagsUpdatedMs = 1)
                apply(migrated)
                offer(migrated)
            }
        }
    }

    private fun Computer.adopt(remote: Home.Tags) =
        copy(tags = ComputerTags.normalized(remote.tags), tagsUpdatedMs = remote.updatedMs)

    private fun apply(pc: Computer) {
        state.update { st ->
            st.copy(machines = st.machines.map { machine ->
                if (machine.computer.device != pc.device || machine.computer.fingerprint != pc.fingerprint) machine
                else machine.copy(computer = machine.computer.copy(tags = pc.tags, tagsUpdatedMs = pc.tagsUpdatedMs))
            })
        }
        if (!state.value.demoMode) writes.launch(pc.device) { save(pc) }
    }

    private fun offer(pc: Computer, retry: Boolean = false) {
        val tags = Home.Tags(pc.tags, pc.tagsUpdatedMs)
        val active = sending[pc.device]
        if (active != null) {
            if (active.tags != tags) active.waiting = pc
            else active.reconcile = true
            return
        }
        sending[pc.device] = Offer(tags, retry)
        scope.launch {
            val answer = try {
                send(pc.device, tags)
            } catch (_: Exception) {
                // Losing a shared dial can cancel just this request. Release its
                // slot so the next live home can retry the saved edit.
                currentCoroutineContext().ensureActive()
                null
            }
            finished(pc, answer)
        }
    }

    @Synchronized
    private fun finished(sent: Computer, answer: Home.Tags?) {
        val completed = sending.remove(sent.device) ?: return
        val next = completed.waiting
        val pc = current(sent.device) ?: return
        if (state.value.demoMode || pc.fingerprint != sent.fingerprint) return
        // A newer edit supersedes this response. Otherwise even a lower
        // timestamp is authoritative when the daemon corrected a fast clock.
        if (next != null && pc.tagsUpdatedMs == next.tagsUpdatedMs && pc.tags == next.tags) {
            offer(pc)
            return
        }
        if (pc.tagsUpdatedMs != sent.tagsUpdatedMs || pc.tags != sent.tags) return
        if (answer == null) {
            // A reconnect may have asked for this edit while the previous
            // connection was still failing. Coalesce those homes into one retry.
            if (completed.reconcile && !completed.retry) offer(pc, retry = true)
        } else {
            val newest = completed.newestHome?.takeIf { it.updatedMs > answer.updatedMs } ?: answer
            val updated = pc.adopt(newest)
            if (updated != pc) apply(updated)
        }
    }
}
