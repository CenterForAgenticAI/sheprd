package org.sheprd.fleetlog

import org.bouncycastle.asn1.x9.ECNamedCurveTable
import org.bouncycastle.crypto.params.ECDomainParameters
import org.bouncycastle.crypto.params.ECPrivateKeyParameters
import org.bouncycastle.crypto.signers.ECDSASigner
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.Base64Url
import org.sheprd.model.SheprdJson
import java.math.BigInteger

class FleetProtocolTests {
    @Test
    fun encodesPhoneBundleAndJoinMessageDeterministically() {
        val fleetPub = ByteArray(33) { if (it == 0) 0x02 else (it + 1).toByte() }
        val dialPub = ByteArray(33) { if (it == 0) 0x03 else (it + 10).toByte() }
        val tunnelPub = ByteArray(32) { (it + 20).toByte() }
        val bundle = FleetCodec.encodePhoneBundle(fleetPub, "Pixel 10a", dialPub, tunnelPub)

        // 33 (key) + 1 (kind=2) + 2 + 9 ("Pixel 10a") + 33 (dial) + 32 (tunnel) + 1 (ssh=None) + 1 (host=None) = 112
        assertEquals(112, bundle.size)
        assertEquals(2.toByte(), bundle[33])
        assertEquals(0.toByte(), bundle[110])
        assertEquals(0.toByte(), bundle[111])

        val fleetId = ByteArray(32) { 0x42 }
        val joinMsg = FleetCodec.joinMessage(fleetId, bundle)
        assertTrue(joinMsg.decodeToString().startsWith("sheprd-fleet-v1/join"))
        assertEquals("sheprd-fleet-v1/join".length + 32 + bundle.size, joinMsg.size)
    }

    @Test
    fun computesLinkDeviceIdAndSignedLinkOp() {
        val deviceKey = ByteArray(65) { if (it == 0) 0x04 else (it * 3).toByte() }
        val devId = FleetCodec.linkDeviceId(deviceKey)
        assertTrue(devId.startsWith("fleet-"))
        assertEquals("fleet-".length + 32, devId.length)

        val fleetId = ByteArray(32) { 0x11 }
        val signerId = ByteArray(32) { 0x22 }
        val hostId = ByteArray(32) { 0x33 }
        val p1 = ByteArray(32) { 0x02 }
        val p2 = ByteArray(32) { 0x01 }

        val op = FleetCodec.buildSignedLinkOp(
            fleetId32 = fleetId,
            signerId32 = signerId,
            seq = 7L,
            issuedMs = 1_700_000_000_000L,
            parents = listOf(p1, p2),
            hostId32 = hostId,
            deviceKey65 = deviceKey,
            sign = { ByteArray(64) { 0xAA.toByte() } },
        )
        assertEquals(64, op.idHex.length)
        // Signed bytes + 64-byte signature
        assertTrue(op.encoded.size > 64)
        // Parents sorted lexicographically: p2 (0x01...) must come before p1 (0x02...)
        val parentsOffset = "sheprd-fleet-v1".length + 1 + 32 + 32 + 8 + 8 + 1
        assertEquals(0x01.toByte(), op.encoded[parentsOffset])
        assertEquals(0x02.toByte(), op.encoded[parentsOffset + 32])
    }

    @Test
    fun verifiesSignedFleetRouteAndRejectsTamperedRoute() {
        val spec = ECNamedCurveTable.getByName("secp256r1")
        val domain = ECDomainParameters(spec.curve, spec.g, spec.n, spec.h)
        val privInt = BigInteger("1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef", 16)
        val pubPoint = domain.g.multiply(privInt).normalize()
        val pubKey65 = pubPoint.getEncoded(false)
        assertEquals(65, pubKey65.size)

        // Fake DER cert embedding the uncompressed key so CA hash and key-in-cert checks pass
        val fakeCert = byteArrayOf(0x30, 0x59) + pubKey65 + byteArrayOf(0x01, 0x02)
        val hostId = FleetCodec.sha256(fakeCert)

        val selfPayload = FleetCodec.Writer().apply {
            raw(hostId)
            u64(3L)
            text("route-abc")
            u16(1); text("https://sfo3.relay.sheprd.org")
            text("id-xyz")
            u16(1); text("100.64.0.5:41337")
            u16(1); text("ssh-ed25519 AAAAtest")
            u64(1_700_000_000_000L)
        }.toByteArray()
        val message = "sheprd-fleet-v1/self".toByteArray(Charsets.UTF_8) + selfPayload

        val signer = ECDSASigner()
        signer.init(true, ECPrivateKeyParameters(privInt, domain))
        val rs = signer.generateSignature(FleetCodec.sha256(message))
        fun to32(v: BigInteger): ByteArray {
            val raw = v.toByteArray()
            return when {
                raw.size == 32 -> raw
                raw.size > 32 -> raw.copyOfRange(raw.size - 32, raw.size)
                else -> ByteArray(32).also { raw.copyInto(it, 32 - raw.size) }
            }
        }
        val sig64 = to32(rs[0]) + to32(rs[1])

        val route = FleetRoute(
            host = FleetCodec.toHex(hostId),
            certificate = Base64Url.encode(fakeCert),
            key = Base64Url.encode(pubKey65),
            record = Base64Url.encode(message),
            signature = Base64Url.encode(sig64),
        )
        val verified = FleetCodec.verifyRoute(route)
        assertNotNull(verified)
        assertEquals("route-abc", verified!!.relay.route)
        assertEquals("id-xyz", verified.relay.identity)
        assertEquals(listOf("https://sfo3.relay.sheprd.org"), verified.relay.relays)
        assertEquals(3L, verified.rev)

        // Tamper with signature -> must fail verification
        val badSig = sig64.copyOf().also { it[0] = (it[0].toInt() xor 0xFF).toByte() }
        assertNull(FleetCodec.verifyRoute(route.copy(signature = Base64Url.encode(badSig))))
    }

    @Test
    fun parsesFleetApiStatusAndHostLinks() {
        val fleetJson = """
            {
              "view": {
                "fleet": "b216a560b04787cd1a34120a7158e47f252b193ff6d730c77c151493b89c3957",
                "me": "5f40730c9eceff1a52c0dc26d1ca9ae2d47778d1a3e61f289f259cdd071bc468",
                "members": [
                  { "id": "m1", "name": "m4max", "kind": "computer" }
                ],
                "hosts": [
                  { "id": "h1", "name": "m4-pro-1", "kind": "member", "user": "penso", "added_by": "m1", "relays": ["https://sfo3.relay.sheprd.org"], "held": false },
                  { "id": "h2", "name": "framework", "kind": "agent", "user": "penso", "added_by": "m1", "relays": [], "held": false }
                ]
              },
              "heads": ["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"],
              "join": "member",
              "next": { "fleet": "b216a560b04787cd1a34120a7158e47f252b193ff6d730c77c151493b89c3957", "seq": 1, "parents": ["aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"] },
              "reach": [{ "host": "h1", "direct": ["100.64.0.10:41337", "127.0.0.1:41337"] }]
            }
        """.trimIndent()
        val status = SheprdJson.decodeFromString(FleetApiStatus.serializer(), fleetJson)
        assertEquals("member", status.join)
        assertEquals(2, status.view?.hosts?.size)
        assertTrue(status.view!!.hosts[0].runsSheprd)
        assertFalse(status.view!!.hosts[1].runsSheprd)
        assertEquals(listOf("https://100.64.0.10:41337"), status.originsOf("h1"))

        val hostsJson = """
            {
              "hosts": [
                { "host": "ssh:1", "name": "m4-pro-1", "state": "offered" },
                { "host": "ssh:2", "name": "m4-pro-2", "state": "allowed" },
                { "host": "ssh:3", "name": "studio", "state": "failed", "reason": "SSH refused" },
                {
                  "host": "ssh:4",
                  "name": "m5max",
                  "state": "paired",
                  "device": "dev-99",
                  "computer": "m5max",
                  "fingerprint": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                  "origins": ["https://100.64.0.11:41337"]
                }
              ]
            }
        """.trimIndent()
        val hosts = SheprdJson.decodeFromString(HostsResponse.serializer(), hostsJson)
        assertEquals(4, hosts.hosts.size)
        assertTrue(hosts.hosts[0].state is HostState.Offered)
        assertTrue(hosts.hosts[1].state is HostState.Allowed)
        assertEquals("SSH refused", (hosts.hosts[2].state as HostState.Failed).reason)
        assertEquals("dev-99", (hosts.hosts[3].state as HostState.Paired).device)
    }

    @Test
    fun parsesFleetSyncAppliedWithAndWithoutCheckpoint() {
        val plain = SheprdJson.decodeFromString(
            FleetSyncApplied.serializer(),
            """{"fleet":"f1","heads":["h1"],"ops":["op1"],"refused":0,"more":false}"""
        )
        assertNull(plain.checkpoint)
        assertEquals(listOf("op1"), plain.ops)

        val pruned = SheprdJson.decodeFromString(
            FleetSyncApplied.serializer(),
            """{"fleet":"f1","heads":["h2"],"ops":[],"refused":0,"more":true,"checkpoint":{"op":"cp-op","state":"cp-state"}}"""
        )
        assertEquals(FleetCheckpoint(op = "cp-op", state = "cp-state"), pruned.checkpoint)
        assertTrue(pruned.more)
    }
}
