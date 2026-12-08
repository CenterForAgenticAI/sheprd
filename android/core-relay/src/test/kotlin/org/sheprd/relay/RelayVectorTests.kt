package org.sheprd.relay

import kotlinx.serialization.Serializable
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import org.sheprd.model.SheprdJson
import java.io.File

class RelayVectorTests {
    @Serializable
    data class FramingFile(val cases: List<FramingCase>)

    @Serializable
    data class FramingCase(val encoded: String, val messages: List<String>)

    private fun hex(s: String): ByteArray =
        ByteArray(s.length / 2) { i -> s.substring(i * 2, i * 2 + 2).toInt(16).toByte() }

    private fun vectorFile(name: String): File {
        val candidates = listOf(
            File("../../crates/sheprd-relay/vectors/$name.json"),
            File("../crates/sheprd-relay/vectors/$name.json"),
            File("crates/sheprd-relay/vectors/$name.json"),
        )
        return candidates.firstOrNull { it.exists() } ?: error("Vector $name.json not found")
    }

    @Test
    fun framingMatchesRustVectorsByteForByte() {
        val vectors = SheprdJson.decodeFromString<FramingFile>(vectorFile("framing").readText())
        for (c in vectors.cases) {
            val encoded = c.messages.map { RelayFraming.encode(hex(it)) }.reduce { a, b -> a + b }
            assertArrayEquals(hex(c.encoded), encoded)

            val deframer = RelayFraming.Deframer()
            val out = mutableListOf<ByteArray>()
            val first = deframer.push(encoded)
            if (first != null) out.add(first)
            while (true) {
                val next = deframer.next() ?: break
                out.add(next)
            }
            assertEquals(c.messages.size, out.size)
            c.messages.forEachIndexed { idx, expected -> assertArrayEquals(hex(expected), out[idx]) }
        }
    }

    @Test
    fun deframerEnforcesCap() {
        val encoded = RelayFraming.encode(ByteArray(32))
        val deframer = RelayFraming.Deframer(cap = 16)
        assertThrows(RelayFraming.Error.OverCap::class.java) { deframer.push(encoded) }
    }

    @Test
    fun pairingDialKeyIsDeterministicAndSigns() {
        val secret = ByteArray(32) { it.toByte() }
        val k1 = RelayProof.pairingDialKey(secret)
        val k2 = RelayProof.pairingDialKey(secret)
        assertArrayEquals(k1.privateBytes, k2.privateBytes)
        assertEquals(33, k1.compressedPublicBytes.size)
        val signed = RelayProof.dialSigned("us.relay.sheprd.org", ByteArray(32), k1.route)
        val hello = RelayProof.Hello.sign(k1, signed)
        assertEquals(86, hello.signature.length) // 64 bytes base64url unpadded = 86 chars
    }

    @Test
    fun proofNameAndDialUrlNormalizeSchemesPortsAndPrefixes() {
        val route = ByteArray(32) { 0x42 }
        val routeB64 = org.sheprd.model.Base64Url.encode(route)
        assertEquals("sfo3.relay.sheprd.org", RelayProof.proofName("https://sfo3.relay.sheprd.org"))
        assertEquals("sfo3.relay.sheprd.org", RelayProof.proofName("https://SFO3.RELAY.SHEPRD.ORG:443/"))
        assertEquals("sfo3.relay.sheprd.org/edge", RelayProof.proofName("https://sfo3.relay.sheprd.org/edge/"))
        assertEquals("127.0.0.1:8080", RelayProof.proofName("http://127.0.0.1:8080"))
        assertEquals("127.0.0.1", RelayProof.proofName("http://127.0.0.1:80"))
        assertEquals("relay.example.org", RelayProof.proofName("relay.example.org"))

        assertEquals(
            "wss://sfo3.relay.sheprd.org/v1/dial/$routeB64",
            RelayProxy.buildDialUrl("https://sfo3.relay.sheprd.org/", route),
        )
        assertEquals(
            "wss://sfo3.relay.sheprd.org/v1/dial/$routeB64",
            RelayProxy.buildDialUrl("sfo3.relay.sheprd.org", route),
        )
        assertEquals(
            "ws://127.0.0.1:8080/v1/dial/$routeB64",
            RelayProxy.buildDialUrl("http://127.0.0.1:8080/", route),
        )
    }
}
