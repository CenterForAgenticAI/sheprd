package org.sheprd.remote.data

import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put
import org.sheprd.model.AddressAttempt
import org.sheprd.model.AddressAttempts
import org.sheprd.model.Computer
import org.sheprd.model.LinkLog
import org.sheprd.model.LiveEvent
import org.sheprd.model.OriginKind
import org.sheprd.model.PhoneLink
import org.sheprd.model.PhoneLinks
import java.util.concurrent.ConcurrentHashMap

/**
 * Answers a paired computer's agents driving this app (`sheprd phone`
 * there, `control::phone`): which screen is in front, how the phone
 * reaches its computers (`links`), retrying them, and opening a computer's
 * page, so an agent can debug a link without the person describing it.
 * Everything but `retry`, which shows nothing, is refused while the app is
 * locked; commands this app does not take are refused as `other`.
 */
class AgentDriver {
    /** Whether the app is unlocked on screen, as the root view says. */
    @Volatile var unlocked = false

    /** The screen in front; null for one no `control::phone::Screen` names. */
    @Volatile var front: Front? = null

    /** A screen as `control::phone::Screen`, and the computer it is of, when only that one may hear of it. */
    data class Front(val screen: JsonObject, val device: String? = null)

    /** Each computer's latest link events. */
    val log = LinkLog()
    private val seen = ConcurrentHashMap<String, Long>()
    private val _opens = Channel<String>(Channel.CONFLATED)

    /** The computer whose page an agent opened, by device id, for the root view to show once. */
    val opens: Flow<String> = _opens.receiveAsFlow()

    /** [device] just sent its home. */
    fun seen(device: String) {
        seen[device] = System.currentTimeMillis()
    }

    fun forget(device: String) {
        seen.remove(device)
        log.forget(device)
    }

    /**
     * Logs [computer]'s link going [status] at [origin], and, when it went
     * offline with no address answering, how each one failed.
     */
    fun logStatus(computer: Computer, status: MachineLinkState, origin: String?, reason: String?, tried: AddressAttempts?) {
        if (status == MachineLinkState.CONNECTING) return
        val address = origin?.let { if (it in computer.origins) OriginKind.host(it) else "relay" }
        log.add(computer.device, wire(status) + (address?.let { " at $it" } ?: "") + (reason?.let { ": $it" } ?: ""))
        val unanswered = tried?.byKey?.values?.none { it == AddressAttempt.Answered } == true
        if (status == MachineLinkState.OFFLINE && unanswered) LinkLog.failures(tried).forEach { log.add(computer.device, it) }
    }

    /**
     * The outcome for [drive] from computer [asking], and the computers
     * whose links to retry once it is sent.
     */
    fun outcome(
        asking: String,
        drive: LiveEvent.Drive,
        machines: List<MachineState>,
        attempts: Map<String, AddressAttempts>,
        lockRequired: Boolean,
    ): Pair<JsonObject, List<String>> {
        val locked = lockRequired && !unlocked
        fun find(query: String) = machines.firstOrNull { PhoneLinks.named(query, it.computer.name, it.computer.device) }
        val none = emptyList<String>()
        // The person's switch holds here, whatever the computer sends: a
        // computer unknown or turned off is refused, as iOS does.
        val asker = machines.firstOrNull { it.computer.device == asking }?.computer
        if (asker == null || asker.agentsOff) return refused("off") to none
        return when (drive.command) {
            "state" -> done(asking, locked) to none
            // Retrying shows nothing, so it is allowed behind the lock too;
            // there a name is not looked up, so the answer never says which
            // computers are paired: every link not online retries instead.
            "retry" -> {
                val targets = drive.computer?.takeIf { !locked }
                    ?.let { listOf(find(it) ?: return refused("not_found") to none) }
                    ?: machines.filter { it.status != MachineLinkState.ONLINE }
                done(asking, locked) to targets.map { it.computer.device }
            }
            "links" -> {
                if (locked) return refused("locked") to none
                val chosen = drive.computer?.let { listOf(find(it) ?: return refused("not_found") to none) } ?: machines
                // Only the asking computer's own link names where it is.
                val links = chosen.map {
                    val link = link(it, attempts[it.computer.device])
                    if (it.computer.device == asking) link else link.redacted()
                }
                PhoneLinks.outcome(PhoneLinks.fit(drive.id, links)) to none
            }
            "open" -> {
                val to = drive.to ?: return refused("other") to none
                if (to.text("screen") != "computer") return refused("other") to none
                if (locked) return refused("locked") to none
                val machine = find(to.text("computer").orEmpty()) ?: return refused("not_found") to none
                _opens.trySend(machine.computer.device)
                front = Front(computerScreen(machine.computer.device), machine.computer.device)
                done(asking, locked) to none
            }
            else -> refused("other") to none
        }
    }

    private fun link(machine: MachineState, tried: AddressAttempts?): PhoneLink {
        val pc = machine.computer
        val online = machine.status == MachineLinkState.ONLINE
        val address = machine.activeOrigin?.takeIf { online }?.let { if (it in pc.origins) OriginKind.host(it) else "relay" }
        return PhoneLink(
            name = pc.name,
            device = pc.device,
            status = wire(machine.presentedStatus),
            reason = machine.diagnostic?.takeIf { machine.status == MachineLinkState.OFFLINE },
            address = address,
            seenMs = seen[pc.device],
            attempts = PhoneLinks.attempts(pc, machine.activeOrigin, tried ?: AddressAttempts()),
            log = log.lines(pc.device),
        )
    }

    private fun done(asking: String, locked: Boolean): JsonObject = buildJsonObject {
        put("outcome", "done")
        put("state", buildJsonObject {
            // A screen of another computer's is not this one's to know.
            front?.takeIf { !locked && (it.device == null || it.device == asking) }?.let { put("screen", it.screen) }
            if (locked) put("locked", true)
        })
    }

    private fun refused(reason: String): JsonObject = buildJsonObject {
        put("outcome", "refused")
        put("reason", reason)
    }

    companion object {
        private fun JsonObject.text(key: String): String? = (this[key] as? JsonPrimitive)?.contentOrNull

        fun wire(status: MachineLinkState): String = when (status) {
            MachineLinkState.ONLINE -> "online"
            MachineLinkState.CONNECTING -> "connecting"
            MachineLinkState.OFFLINE -> "offline"
            MachineLinkState.REVOKED -> "revoked"
            MachineLinkState.OUTDATED -> "outdated"
        }

        fun tabScreen(name: String): JsonObject = buildJsonObject { put("screen", name) }

        fun computerScreen(device: String): JsonObject = buildJsonObject {
            put("screen", "computer")
            put("computer", device)
        }

        /** A pane or workspace screen ([field] [id]) of computer [device], which only it may hear of. */
        fun paneScreen(screen: String, field: String, id: String, device: String) =
            Front(buildJsonObject { put("screen", screen); put(field, id) }, device)
    }
}
