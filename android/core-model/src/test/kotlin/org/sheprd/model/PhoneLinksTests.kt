package org.sheprd.model

import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.ZoneOffset

class PhoneLinksTests {
    private fun link(name: String, status: String, attempts: Int = 3, logLines: Int = 12) = PhoneLink(
        name = name,
        device = "dev-$name",
        status = status,
        reason = if (status == "offline") "Timed out" else null,
        address = if (status == "online") "192.168.1.20" else null,
        attempts = List(attempts) { PhoneAttempt("100.64.0.$it", "Tailscale", "failed", "Timed out") },
        log = List(logLines) { "12:00:0$it offline: every address failed with a long explanation ${"x".repeat(60)}" },
    )

    @Test
    fun aComputerIsNamedByItsDeviceOrItsNameInAnyCase() {
        assertTrue(PhoneLinks.named("dev-1", name = "m4max", device = "dev-1"))
        assertTrue(PhoneLinks.named("M4MAX", name = "m4max", device = "dev-1"))
        assertTrue(PhoneLinks.named("cafe", name = "Café", device = "dev-1"))
        assertFalse(PhoneLinks.named("DEV-1", name = "m4max", device = "dev-1"))
        assertFalse(PhoneLinks.named("m4", name = "m4max", device = "dev-1"))
    }

    @Test
    fun whatFitsIsLeftWhole() {
        val links = listOf(link("a", "online", logLines = 2), link("b", "offline", logLines = 2))
        assertEquals(links, PhoneLinks.fit(1, links))
    }

    @Test
    fun logsGoFirstThenTheTriesOfComputersOnline() {
        val links = listOf(link("a", "online"), link("b", "offline"), link("c", "offline"))
        val noLogs = links.map { it.copy(log = emptyList()) }
        val budget = PhoneLinks.encodedSize(7, noLogs)
        assertEquals(noLogs, PhoneLinks.fit(7, links, maxBytes = budget))

        val onlineBare = noLogs.map { if (it.status == "online") it.copy(attempts = emptyList()) else it }
        val fitted = PhoneLinks.fit(7, links, maxBytes = budget - 1)
        assertEquals(onlineBare, fitted)
    }

    @Test
    fun thenEveryonesTriesThenTheLastComputers() {
        val links = listOf(link("a", "online"), link("b", "offline"), link("c", "connecting"))
        val bare = links.map { it.copy(log = emptyList(), attempts = emptyList()) }
        assertEquals(bare, PhoneLinks.fit(1, links, maxBytes = PhoneLinks.encodedSize(1, bare)))
        assertEquals(bare.dropLast(1), PhoneLinks.fit(1, links, maxBytes = PhoneLinks.encodedSize(1, bare) - 1))
        assertEquals(emptyList<PhoneLink>(), PhoneLinks.fit(1, links, maxBytes = 10))
    }

    @Test
    fun manyComputersFitTheSocketsLimit() {
        val links = List(20) { link("computer-$it", if (it % 2 == 0) "online" else "offline", attempts = 6) }
        val fitted = PhoneLinks.fit(123, links)
        assertTrue(PhoneLinks.encodedSize(123, fitted) <= PhoneLinks.MAX_BYTES)
        assertTrue(fitted.isNotEmpty())
    }

    @Test
    fun theDrivenAnswerReadsAsTheComputerExpects() {
        val one = PhoneLink(
            name = "m4max", device = "d1", status = "offline", reason = "Timed out", seenMs = 1_700_000_000_000,
            attempts = listOf(PhoneAttempt.of("100.64.0.2", "Tailscale", AddressAttempt.Failed("Refused")), PhoneAttempt.of("relay", "Relay", null)),
        )
        val message = LiveRequest.Driven(9, PhoneLinks.outcome(listOf(one))).toJsonObject()
        assertEquals("driven", message["type"]!!.jsonPrimitive.content)
        assertEquals(9L, message["id"]!!.jsonPrimitive.content.toLong())
        // `control::phone::Outcome` is flattened into `driven`.
        assertEquals("links", message["outcome"]!!.jsonPrimitive.content)
        val link = message["links"]!!.jsonArray.single().jsonObject
        assertEquals(1_700_000_000_000L, link["seen_ms"]!!.jsonPrimitive.content.toLong())
        assertFalse("log" in link)
        assertFalse("address" in link)
        val attempts = link["attempts"]!!.jsonArray.map { it.jsonObject }
        assertEquals("failed", attempts[0]["result"]!!.jsonPrimitive.content)
        assertEquals("Refused", attempts[0]["reason"]!!.jsonPrimitive.content)
        assertEquals(JsonObject(mapOf("address" to attempts[1]["address"]!!, "kind" to attempts[1]["kind"]!!)), attempts[1])
    }

    @Test
    fun aDriveReadsFromTheLiveSocket() {
        val drive = LiveHome().event("""{"type":"drive","id":4,"command":"open","to":{"screen":"computer","computer":"m4max"}}""")
        assertEquals("open", (drive as LiveEvent.Drive).command)
        assertEquals(4L, drive.id)
        assertEquals("m4max", drive.to!!["computer"]!!.jsonPrimitive.content)
        val links = LiveHome().event("""{"type":"drive","id":5,"command":"links","computer":"M4MAX"}""") as LiveEvent.Drive
        assertEquals("M4MAX", links.computer)
    }

    @Test
    fun theLogKeepsTheLatestTwelveShortStampedLines() {
        var now = 0L
        val log = LinkLog(zone = { ZoneOffset.UTC }, now = { now })
        repeat(14) {
            now = it * 1000L
            log.add("pc", "line $it " + "y".repeat(200))
        }
        val lines = log.lines("pc")
        assertEquals(PhoneLinks.MAX_LOG_LINES, lines.size)
        assertTrue(lines.first().startsWith("00:00:02 line 2 "))
        assertTrue(lines.all { it.length <= PhoneLinks.MAX_LINE_LENGTH })
        log.forget("pc")
        assertEquals(emptyList<String>(), log.lines("pc"))
    }

    @Test
    fun failuresNameEachAddressThatFailed() {
        val tried = AddressAttempts()
            .record("https://100.64.0.2:8443", AddressAttempt.Failed("Timed out"))
            .record("https://192.168.1.20:8443", AddressAttempt.Trying)
            .record(AddressAttempts.RELAY, AddressAttempt.Failed("Refused"))
        assertEquals(listOf("100.64.0.2: Timed out", "relay: Refused"), LinkLog.failures(tried))
    }

    @Test
    fun addressesAreTriedInOrderAndLabelledByKind() {
        val pc = Computer(
            device = "d1", name = "m4max",
            origins = listOf("https://192.168.1.20:8443", "https://127.0.0.1:8443", "https://100.101.1.2:8443", "https://m4max.tail1.ts.net:8443"),
            fingerprint = Fingerprint("00".repeat(32)), relay = RelayRecord(route = "r", identity = "i", relays = listOf("https://relay.example")),
        )
        val tried = AddressAttempts().record("https://100.101.1.2:8443", AddressAttempt.Answered)
        val attempts = PhoneLinks.attempts(pc, activeOrigin = "https://100.101.1.2:8443", tried = tried)
        assertEquals(listOf("100.101.1.2", "192.168.1.20", "m4max.tail1.ts.net", "relay"), attempts.map { it.address })
        assertEquals(listOf("Tailscale", "Local network", "Tailscale", "Relay"), attempts.map { it.kind })
        assertEquals(listOf("answered", null, null, null), attempts.map { it.result })
    }

    @Test
    fun originKinds() {
        assertEquals(OriginKind.LOCAL_NETWORK, OriginKind.of("https://10.0.0.4:8443"))
        assertEquals(OriginKind.LOCAL_NETWORK, OriginKind.of("https://172.20.1.1:8443"))
        assertEquals(OriginKind.OTHER, OriginKind.of("https://172.32.1.1:8443"))
        assertEquals(OriginKind.LOCAL_NAME, OriginKind.of("https://m4max.local:8443"))
        assertEquals(OriginKind.LOOPBACK, OriginKind.of("https://localhost:8443"))
        assertEquals(OriginKind.LOOPBACK, OriginKind.of("https://[::1]:8443"))
        assertEquals(OriginKind.TAILSCALE, OriginKind.of("https://[fd7a:115c:a1e0::1]:8443"))
        assertEquals(OriginKind.LOCAL_NETWORK, OriginKind.of("https://[fe80::1]:8443"))
        assertEquals(OriginKind.OTHER, OriginKind.of("https://example.com"))
        assertEquals("fd7a:115c:a1e0::1", OriginKind.host("https://[fd7a:115c:a1e0::1]:8443"))
    }

    @Test
    fun anotherComputersLinkKeepsOnlyKindsAndResults() {
        val redacted = link("m4max", "online").copy(log = listOf("12:00:00 100.64.0.1: Timed out")).redacted()
        val json = SheprdJson.encodeToString(PhoneLink.serializer(), redacted)
        assertFalse(json, json.contains("100.64") || json.contains("192.168") || json.contains("dev-m4max"))
        assertEquals("direct", redacted.address)
        assertEquals("Tailscale", redacted.attempts.first().kind)
        assertEquals("Timed out", redacted.attempts.first().reason)
        assertTrue(redacted.log.isEmpty())
    }

    @Test
    fun freeTextReasonsBecomeFixedWords() {
        val banned = PhoneLink(
            name = "m4max", status = "relay_banned", reason = "relay.example banned this phone",
            attempts = listOf(PhoneAttempt("h", "Tailscale", "failed", "failed to connect to m4max.local")),
        ).redacted()
        assertEquals("A relay banned this phone's network address", banned.reason)
        assertEquals("Failed", banned.attempts.first().reason)
        val offline = PhoneLink(name = "m4max", status = "offline", reason = "10.0.0.19: refused").redacted()
        assertEquals("Connection failed", offline.reason)
        assertEquals("No address answered (5 tried)", PhoneLink(name = "a", status = "offline", reason = "No address answered (5 tried)").redacted().reason)
        assertEquals("Connection failed", PhoneLink(name = "a", status = "offline", reason = "No address answered (5 tried): 10.0.0.19").redacted().reason)
    }
}
