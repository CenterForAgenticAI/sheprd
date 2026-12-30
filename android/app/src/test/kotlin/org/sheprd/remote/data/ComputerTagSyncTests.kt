package org.sheprd.remote.data

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.ChatLink
import org.sheprd.model.Computer
import org.sheprd.model.ComputerTags
import org.sheprd.model.DemoData
import org.sheprd.model.Fingerprint
import org.sheprd.model.Home
import org.sheprd.model.PaneKey

class ComputerTagSyncTests {
    private val first = DemoData.studio.copy(device = "a", tagsUpdatedMs = 100)
    private val second = DemoData.laptop.copy(device = "b", name = first.name, tags = first.tags, tagsUpdatedMs = 100)

    private fun machine(pc: Computer, unread: Boolean): MachineState {
        val row = Home.ChatRow(pane = "p", tab = "t", title = "Chat", unread = unread)
        val workspace = Home.Workspace(id = "w", label = "App", cwd = "/app", chats = listOf(row))
        return MachineState(pc, home = Home(computer = pc.name, fingerprint = pc.fingerprint.hex,
            connected = true, waiting = 0, workspaces = listOf(workspace)))
    }

    private val state = MutableStateFlow(FleetUiState(machines = listOf(machine(first, false), machine(second, true))))
    private val paired get() = state.value.machines.map { it.computer }

    @Test fun notificationFollowsUnreadChatAfterOfflineRetagAcrossFilters() = runBlocking {
        val link = requireNotNull(ChatLink.parse(ChatLink.forChat(second, "p").toUriString()))
        assertEquals(second.fingerprint.hex, link.fingerprintPrefix)
        val saved = mutableListOf<Computer>()
        coroutineScope {
            val sync = ComputerTagSync(this, state, { saved += it }) { _, _ -> throw AssertionError("Unexpected send") }
            sync.home(second.device, Home.Tags(listOf("Home"), 200))
        }
        assertEquals(listOf(second.copy(tags = listOf("Home"), tagsUpdatedMs = 200)), saved)
        val chats = state.value.chatItems
        fun shown(tag: String) = chats.filter { ComputerTags.matches(it.computer.tags, tag) }.map { it.key }
        val target = PaneKey(second.device, "p")
        assertEquals(listOf(target), shown("home"))
        assertEquals(listOf(PaneKey(first.device, "p")), shown("work"))
        assertEquals(target, link.target(paired))
        assertEquals(target, chats.single { it.unread }.key)
        val opened = chats.single { it.key == link.target(paired) }
        opened.selection.requireReadTarget(opened, read = true)
        assertEquals(target, opened.selection.key)
    }

    @Test fun missingUnknownAndAmbiguousIdentitiesNeverFallBackToNameOrFirstComputer() {
        val link = ChatLink.forChat(second, "p")
        assertNull(link.target(listOf(first)))
        assertNull(link.copy(fingerprintPrefix = null).target(paired))
        assertNull(link.copy(fingerprintPrefix = first.fingerprint.hex.take(3)).target(paired))
        val prefix = second.fingerprint.hex.take(16)
        val legacy = link.copy(fingerprintPrefix = prefix.lowercase(), device = null)
        assertEquals(PaneKey(second.device, "p"), legacy.target(paired))
        val collision = first.copy(fingerprint = Fingerprint(prefix + "0".repeat(48)))
        assertNull(legacy.target(listOf(collision, second)))
        assertEquals(PaneKey(second.device, "p"), link.target(listOf(collision, second)))
    }

    @Test fun linkSelectsThePairingThatReceivedItAndRequiresItsCertificate() {
        val again = first.copy(device = "new/pairing+id")
        val link = requireNotNull(ChatLink.parse(ChatLink.forChat(again, "p").toUriString()))
        assertEquals(PaneKey(again.device, "p"), link.target(listOf(first, again)))
        assertNull(link.target(listOf(first)))
        assertNull(link.copy(fingerprintPrefix = first.fingerprint.hex.take(16)).target(listOf(again)))
        assertNull(link.target(listOf(again.copy(fingerprint = second.fingerprint))))
        val legacy = ChatLink(first.fingerprint.hex, first.name, "p")
        assertNull(legacy.target(listOf(first, again)))
        assertEquals(PaneKey(first.device, "p"), legacy.target(listOf(first)))
    }

    @Test fun reconnectDuringAFailingOfferRetriesTheCurrentEditOnlyOnce() = runBlocking {
        val sent = mutableListOf<Home.Tags>()
        lateinit var sync: ComputerTagSync
        coroutineScope {
            sync = ComputerTagSync(this, state, {}) { device, tags ->
                sent += tags
                if (sent.size <= 2) {
                    repeat(3) { sync.home(device, Home.Tags(first.tags, first.tagsUpdatedMs)) }
                }
                throw java.io.IOException("Link lost")
            }
            sync.edit(first.device) { emptyList() }
        }
        assertEquals(2, sent.size)
        assertEquals(sent.first(), sent.last())
        assertTrue(paired.first().tags.isEmpty())
    }

    @Test fun serverWinsEqualEditTimesAndAnOldResponseCannotUndoIt() = runBlocking {
        val saved = mutableListOf<Computer>()
        lateinit var sync: ComputerTagSync
        coroutineScope {
            sync = ComputerTagSync(this, state, { saved += it }) { device, tags ->
                sync.home(device, Home.Tags(listOf("desktop"), tags.updatedMs))
                tags
            }
            sync.edit(first.device) { listOf("phone") }
        }
        assertEquals(listOf("desktop"), paired.first().tags)
        assertEquals(paired.first(), saved.last())
    }

    @Test fun offlineEditRetriesOnReconnectAndAcceptsClockCorrection() = runBlocking {
        val sent = mutableListOf<Home.Tags>()
        val saved = mutableListOf<Computer>()
        coroutineScope {
            val sync = ComputerTagSync(this, state, { saved += it }) { device, tags ->
                assertEquals(second.device, device)
                sent += tags
                throw java.io.IOException("Offline")
            }
            sync.edit(second.device) { emptyList() }
            assertTrue(paired.last().tags.isEmpty())
        }
        assertEquals(paired.last(), saved.single())
        coroutineScope {
            val sync = ComputerTagSync(this, state, { saved += it }) { _, tags ->
                sent += tags
                Home.Tags(tags.tags, 201)
            }
            sync.home(second.device, Home.Tags(listOf("work"), 100))
        }
        assertEquals(2, sent.size)
        assertEquals(sent.first(), sent.last())
        assertEquals(second.copy(tags = emptyList(), tagsUpdatedMs = 201), saved.last())
    }

    @Test fun cancelledDialReleasesOfferAndNewerDesktopEditBeatsLateResponse() = runBlocking {
        val dial = CompletableDeferred<Unit>()
        val retry = CompletableDeferred<Unit>()
        val release = CompletableDeferred<Unit>()
        var attempts = 0
        coroutineScope {
            val sync = ComputerTagSync(this, state, {}) { _, tags ->
                if (++attempts == 1) {
                    dial.complete(Unit)
                    throw CancellationException("Dial stopped")
                }
                retry.complete(Unit)
                release.await()
                tags
            }
            sync.edit(first.device) { it + "local" }
            dial.await()
            sync.home(first.device, Home.Tags(emptyList(), 0))
            kotlinx.coroutines.withTimeout(2000) { retry.await() }
            sync.home(first.device, Home.Tags(listOf("desktop"), paired.first().tagsUpdatedMs + 1))
            release.complete(Unit)
        }
        assertEquals(listOf("desktop"), paired.first().tags)
    }

    @Test fun correctedReplyCannotHideANewerDesktopEditAlreadySeenInHome() = runBlocking {
        val fast = first.copy(tags = listOf("phone"), tagsUpdatedMs = 9000)
        state.value = FleetUiState(machines = listOf(machine(fast, true), machine(second, false)))
        val saved = mutableListOf<Computer>()
        val started = CompletableDeferred<Unit>()
        val release = CompletableDeferred<Unit>()
        val sent = mutableListOf<Home.Tags>()
        coroutineScope {
            val sync = ComputerTagSync(this, state, { saved += it }) { _, tags ->
                sent += tags
                started.complete(Unit)
                release.await()
                Home.Tags(tags.tags, 1000)
            }
            sync.home(first.device, Home.Tags(listOf("work"), 100))
            kotlinx.coroutines.withTimeout(2000) { started.await() }
            sync.home(first.device, Home.Tags(listOf("desktop"), 2000))
            sync.home(first.device, Home.Tags(listOf("phone"), 1000))
            release.complete(Unit)
        }
        val expected = first.copy(tags = listOf("desktop"), tagsUpdatedMs = 2000)
        assertEquals(listOf(expected, second), paired)
        assertEquals(listOf(expected), saved)
        assertEquals(listOf(Home.Tags(fast.tags, 9000)), sent)
    }

    @Test fun staleResponseCannotUndoNewerEditAndRepeatedHomesDoNotDuplicateOffers() = runBlocking {
        val sent = mutableListOf<List<String>>()
        val release = CompletableDeferred<Unit>()
        coroutineScope {
            val sync = ComputerTagSync(this, state, {}) { _, tags ->
                sent += tags.tags
                release.await()
                tags
            }
            sync.edit(first.device) { it + "one" }
            sync.home(first.device, Home.Tags(emptyList(), 0))
            sync.edit(first.device) { it + "two" }
            sync.edit(first.device) { it + "three" }
            release.complete(Unit)
        }
        val latest = listOf("work", "one", "two", "three")
        assertEquals(listOf(listOf("work", "one"), latest), sent)
        assertEquals(latest, paired.first().tags)
    }

    @Test fun legacyLocalTagsReachAnUntouchedDaemonAndNewerClearsWin() = runBlocking {
        state.value = FleetUiState(machines = listOf(machine(first.copy(tagsUpdatedMs = 0), true)))
        val sent = mutableListOf<Home.Tags>()
        coroutineScope {
            val sync = ComputerTagSync(this, state, {}) { _, tags -> sent += tags; tags }
            sync.home(first.device, Home.Tags(emptyList(), 0))
        }
        assertEquals(listOf(Home.Tags(listOf("work"), 1)), sent)
        val sync = ComputerTagSync(this, state, {}) { _, tags -> tags }
        sync.home(first.device, Home.Tags(emptyList(), 200))
        assertTrue(paired.single().tags.isEmpty())
    }

    @Test fun tagMatchingAndLimitsFollowTheDaemon() {
        assertEquals(listOf("Home Lab"), ComputerTags.normalized(listOf(" Home  Lab ", "HOME lab", " ")))
        assertEquals(8, ComputerTags.normalized((1..10).map { it.toString() }).size)
        assertEquals(listOf("🦊".repeat(24)), ComputerTags.normalized(listOf("🦊".repeat(25))))
        val distinct = ComputerTags.normalized(listOf("I", "ı"))
        assertEquals(listOf("I", "ı"), distinct)
        assertEquals("ı", ComputerTags.active(distinct, "ı"))
        assertTrue(!ComputerTags.matches(listOf("I"), "ı"))
        assertEquals(listOf("work"), ComputerTags.all(listOf(first, second.copy(tags = listOf("Work")))))
    }
}
