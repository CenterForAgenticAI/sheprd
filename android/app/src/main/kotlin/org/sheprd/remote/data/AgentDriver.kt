package org.sheprd.remote.data

import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.put
import org.sheprd.model.AddressAttempt
import org.sheprd.model.AddressAttempts
import org.sheprd.model.AgentHighlight
import org.sheprd.model.AgentRoute
import org.sheprd.model.AgentScreen
import org.sheprd.model.Computer
import org.sheprd.model.LinkLog
import org.sheprd.model.LiveEvent
import org.sheprd.model.OriginKind
import org.sheprd.model.PhoneLink
import org.sheprd.model.PhoneLinks
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong

/**
 * Answers a paired computer's agents driving this app (`sheprd phone`
 * there, `control::phone`), as iOS does: which screen is in front, opening
 * a screen, showing a note, guiding with a highlighted settings row, how
 * the phone reaches its computers (`links`), and retrying them. Every open
 * and note says which computer's agent did it. Everything but `state` and
 * `retry`, which show nothing, is refused while the app is locked;
 * commands this app does not take are refused as `other`.
 */
class AgentDriver {
    /** Whether the app is unlocked on screen, as the root view says. */
    @Volatile var unlocked = false

    /** The screen in front; null for one no `control::phone::Screen` names. */
    @Volatile var front: Front? = null

    /** A screen as `control::phone::Screen`, and the computer it is of, when only that one may hear of it. */
    data class Front(val screen: JsonObject, val device: String? = null)

    /**
     * A card along the top saying what an agent did: its note, a guide that
     * stays until cleared, or that it opened the screen in front, so the
     * screen never changes unexplained. A tap opens [from], the asking
     * agent's chat or terminal on [device], when it named one.
     */
    data class Banner(
        val id: Long,
        val computer: String,
        val text: String,
        val note: Boolean,
        val from: AgentScreen? = null,
        val device: String? = null,
    ) {
        /** How long it stays unless tapped away; a guide stays. */
        val shownMs: Long get() = if (note) 8_000 else 3_000
    }

    /** Where an agent sent the app: [screen] of computer [device], resolved to [route] for a pane or workspace. */
    data class Navigation(val screen: AgentScreen, val device: String, val route: AgentRoute? = null)

    /** Each computer's latest link events. */
    val log = LinkLog()
    private val seen = ConcurrentHashMap<String, Long>()
    private val ids = AtomicLong()
    private val _navigations = Channel<Navigation>(Channel.CONFLATED)

    /** Where agents sent the app, for the root view to show once. */
    val navigations: Flow<Navigation> = _navigations.receiveAsFlow()

    private val _banner = MutableStateFlow<Banner?>(null)
    private val _guide = MutableStateFlow<Banner?>(null)
    private val _highlight = MutableStateFlow<AgentHighlight?>(null)

    /** A passing note, or word of what an agent opened. */
    val banner: StateFlow<Banner?> = _banner.asStateFlow()

    /** Persistent guidance, until its agent clears it or the person dismisses it. */
    val guide: StateFlow<Banner?> = _guide.asStateFlow()

    /** The settings row a guide points at. */
    val highlight: StateFlow<AgentHighlight?> = _highlight.asStateFlow()

    /**
     * Which computer's guide shows. It, the guide, the highlight, and the
     * note change together under this object's lock, as each computer's
     * socket answers its drives on its own thread.
     */
    private var guiding: String? = null

    /** Dismisses [item], the guide included when it is one. */
    @Synchronized
    fun dismiss(item: Banner) {
        _banner.compareAndSet(item, null)
        if (_guide.value?.id == item.id) clearGuide()
    }

    private fun clearGuide() {
        _guide.value = null
        _highlight.value = null
        guiding = null
    }

    /** Ends [device]'s guide, once its agents are turned off or it is forgotten. */
    @Synchronized
    fun stopGuiding(device: String) {
        if (guiding == device) clearGuide()
    }

    /**
     * A tap on [item]: dismisses it and says where its agent's chat or
     * terminal is, when it named one [machines] still lists and its
     * computer's agents are still allowed.
     */
    @Synchronized
    fun tapped(item: Banner, machines: List<MachineState>): Navigation? {
        dismiss(item)
        val from = item.from ?: return null
        val device = item.device ?: return null
        if (!unlocked) return null
        val machine = machines.firstOrNull { it.computer.device == device }?.takeIf { !it.computer.agentsOff } ?: return null
        val route = AgentRoute.of(from, device, machine.home) ?: return null
        return Navigation(from, device, route)
    }

    /** [device] just sent its home. */
    fun seen(device: String) {
        seen[device] = System.currentTimeMillis()
    }

    fun forget(device: String) {
        seen.remove(device)
        log.forget(device)
        stopGuiding(device)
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
    @Synchronized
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
                if (locked) return refused("locked") to none
                val to = AgentScreen.parse(drive.to) ?: return refused("other") to none
                val navigation = navigation(to, asking, ::find) ?: return refused("not_found") to none
                _navigations.trySend(navigation)
                front = frontOf(navigation)
                _banner.value = Banner(ids.incrementAndGet(), asker.name, "Opened by an agent on ${asker.name}", note = false)
                done(asking, locked) to none
            }
            "show" -> {
                if (locked) return refused("locked") to none
                val text = drive.text?.takeIf(::validText) ?: return refused("other") to none
                _banner.value = Banner(ids.incrementAndGet(), asker.name, text, note = true, from(drive), asking)
                done(asking, locked) to none
            }
            "guide" -> {
                if (locked) return refused("locked") to none
                val text = drive.text?.takeIf(::validText) ?: return refused("other") to none
                val target = drive.highlight?.let { AgentHighlight.parse(it) ?: return refused("other") to none }
                guide(asking, Banner(ids.incrementAndGet(), asker.name, text, note = true, from(drive), asking), target)
                done(asking, locked) to none
            }
            "highlight" -> {
                if (locked) return refused("locked") to none
                val target = AgentHighlight.parse(drive.target) ?: return refused("other") to none
                val text = _guide.value?.takeIf { guiding == asking }?.text ?: "Highlighted in Settings"
                guide(asking, Banner(ids.incrementAndGet(), asker.name, text, note = true, from(drive), asking), target)
                done(asking, locked) to none
            }
            "clear_guide" -> {
                if (locked) return refused("locked") to none
                if (guiding != null && guiding != asking) return refused("other") to none
                clearGuide()
                done(asking, locked) to none
            }
            else -> refused("other") to none
        }
    }

    /** Shows [banner] as [asking]'s guide, taking it over from another computer's, and opens [target]'s page. */
    private fun guide(asking: String, banner: Banner, target: AgentHighlight?) {
        if (guiding != asking) clearGuide()
        guiding = asking
        _guide.value = banner
        _highlight.value = target
        if (target != null) {
            val navigation = Navigation(AgentScreen.SettingsPage(target.page), asking)
            _navigations.trySend(navigation)
            front = frontOf(navigation)
        }
    }

    /** Where [screen] of computer [asking] leads; null when it lists no such pane, workspace, or computer. */
    private fun navigation(screen: AgentScreen, asking: String, find: (String) -> MachineState?): Navigation? = when (screen) {
        is AgentScreen.Computer -> find(screen.computer)?.let { Navigation(AgentScreen.Computer(it.computer.device), it.computer.device) }
        is AgentScreen.Chat, is AgentScreen.Term, is AgentScreen.Workspace, is AgentScreen.Changes -> {
            val home = find(asking)?.home
            AgentRoute.of(screen, asking, home)?.let { Navigation(screen, asking, it) }
        }
        else -> Navigation(screen, asking)
    }

    private fun from(drive: LiveEvent.Drive): AgentScreen? = AgentScreen.parse(drive.from)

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

        /** Whether [text] may be shown: not blank, and at most 500 characters (`control::phone::MAX_TEXT_CHARS`). */
        fun validText(text: String): Boolean = text.isNotBlank() && text.codePointCount(0, text.length) <= 500

        /** What is in front once [navigation] is shown, before the root view says so. */
        fun frontOf(navigation: Navigation): Front = when (val route = navigation.route) {
            is AgentRoute.Chat -> paneScreen("chat", "pane", route.key.pane, route.key.device)
            is AgentRoute.Term -> paneScreen("term", "pane", route.key.pane, route.key.device)
            is AgentRoute.Workspace -> paneScreen("workspace", "workspace", route.key.workspace, route.key.device)
            is AgentRoute.Changes -> paneScreen("changes", "workspace", route.key.workspace, route.key.device)
            null -> when (navigation.screen) {
                is AgentScreen.Computer, AgentScreen.NewWorkspace -> Front(navigation.screen.toJson(), navigation.device)
                else -> Front(navigation.screen.toJson())
            }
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
