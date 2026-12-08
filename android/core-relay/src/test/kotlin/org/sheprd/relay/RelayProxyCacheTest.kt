package org.sheprd.relay

import org.bouncycastle.pqc.crypto.mlkem.MLKEMKeyGenerationParameters
import org.bouncycastle.pqc.crypto.mlkem.MLKEMKeyPairGenerator
import org.bouncycastle.pqc.crypto.mlkem.MLKEMParameters
import org.bouncycastle.pqc.crypto.mlkem.MLKEMPublicKeyParameters
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.sheprd.model.Base64Url
import org.sheprd.model.RelayRecord
import org.sheprd.tunnel.Tunnel
import java.security.SecureRandom
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

class RelayProxyCacheTest {
    private val rng = SecureRandom()

    private fun randomIdentityB64(): String {
        val x25519 = Tunnel.X25519KeyPair.generate(rng).publicBytes
        val gen = MLKEMKeyPairGenerator()
        gen.init(MLKEMKeyGenerationParameters(rng, MLKEMParameters.ml_kem_768))
        val mlkem = (gen.generateKeyPair().public as MLKEMPublicKeyParameters).encoded
        return Base64Url.encode(x25519 + mlkem)
    }

    private fun testKeys(): Pair<RelayProof.P256KeyPair, Tunnel.X25519KeyPair> =
        RelayProof.P256KeyPair.generate(rng) to Tunnel.X25519KeyPair.generate(rng)

    @Test
    fun reusesProxiesForUnchangedRecordAndRebuildsOnEndpointOrIdentityChange() {
        val createdEndpoints = mutableListOf<String>()
        val cache = RelayProxyCache { endpoint, routeBytes, identity, dialKey, tunnelKey ->
            createdEndpoints.add(endpoint)
            RelayProxy(endpoint, routeBytes, identity, dialKey, tunnelKey)
        }
        val keys = testKeys()
        val route1 = Base64Url.encode(ByteArray(32) { 1 })
        val id1 = randomIdentityB64()
        val id2 = randomIdentityB64()

        try {
            val rec1 = RelayRecord(route = route1, identity = id1, relays = listOf("https://r1.example"))
            val first = cache.originsFor("dev-1", rec1) { keys }
            val again = cache.originsFor("dev-1", rec1) { keys }
            assertEquals(1, first.size)
            assertEquals(first, again)
            assertEquals(listOf("https://r1.example"), createdEndpoints)

            val recMovedEndpoint = rec1.copy(relays = listOf("https://r2.example"))
            val moved = cache.originsFor("dev-1", recMovedEndpoint) { keys }
            assertEquals(1, moved.size)
            assertNotEquals(first, moved)
            assertEquals(listOf("https://r1.example", "https://r2.example"), createdEndpoints)

            val recRotatedIdentity = recMovedEndpoint.copy(identity = id2)
            val rotated = cache.originsFor("dev-1", recRotatedIdentity) { keys }
            assertEquals(1, rotated.size)
            assertNotEquals(moved, rotated)
            assertEquals(3, createdEndpoints.size)

            val cleared = cache.originsFor("dev-1", null) { keys }
            assertTrue(cleared.isEmpty())
        } finally {
            cache.closeAll()
        }
    }

    @Test
    fun concurrentCloseWhileLoadingKeysDoesNotDeadlockOrResurrectProxies() {
        val managerLock = Any()
        var proxyCreates = 0
        val cache = RelayProxyCache { endpoint, routeBytes, identity, dialKey, tunnelKey ->
            proxyCreates += 1
            RelayProxy(endpoint, routeBytes, identity, dialKey, tunnelKey)
        }
        val keys = testKeys()
        val rec = RelayRecord(
            route = Base64Url.encode(ByteArray(32) { 2 }),
            identity = randomIdentityB64(),
            relays = listOf("https://r1.example"),
        )
        val enteredKeysProvider = CountDownLatch(1)
        val closeCompleted = CountDownLatch(1)
        val reconnectDone = CountDownLatch(1)
        var originsResult: List<String>? = null

        try {
            // Thread 1 simulates background reconnect calling originsFor -> keysProvider (takes managerLock).
            val t1 = thread {
                originsResult = cache.originsFor("dev-race", rec) {
                    enteredKeysProvider.countDown()
                    assertTrue(closeCompleted.await(5, TimeUnit.SECONDS))
                    synchronized(managerLock) { keys }
                }
                reconnectDone.countDown()
            }

            // Thread 2 simulates Forget button: takes managerLock, then closes proxies.
            assertTrue(enteredKeysProvider.await(5, TimeUnit.SECONDS))
            synchronized(managerLock) {
                cache.close("dev-race")
            }
            closeCompleted.countDown()

            assertTrue("Reconnect thread must finish without deadlock", reconnectDone.await(5, TimeUnit.SECONDS))
            t1.join(5_000)
            assertEquals(emptyList<String>(), originsResult)
            assertEquals(0, proxyCreates)
        } finally {
            cache.closeAll()
        }
    }

    @Test
    fun olderCallPausedInKeysProviderDoesNotReplaceOrCloseNewerRelays() {
        val createdEndpoints = mutableListOf<String>()
        val cache = RelayProxyCache { endpoint, routeBytes, identity, dialKey, tunnelKey ->
            synchronized(createdEndpoints) { createdEndpoints.add(endpoint) }
            RelayProxy(endpoint, routeBytes, identity, dialKey, tunnelKey)
        }
        val keys = testKeys()
        val route = Base64Url.encode(ByteArray(32) { 3 })
        val id = randomIdentityB64()
        val olderRecord = RelayRecord(route = route, identity = id, relays = listOf("https://old.example"))
        val newerRecord = RelayRecord(route = route, identity = id, relays = listOf("https://new.example"))

        val olderEnteredKeys = CountDownLatch(1)
        val newerInstalled = CountDownLatch(1)
        val olderDone = CountDownLatch(1)
        var olderResult: List<String>? = null

        try {
            val olderThread = thread {
                olderResult = cache.originsFor("dev-overlap", olderRecord) {
                    olderEnteredKeys.countDown()
                    assertTrue(newerInstalled.await(5, TimeUnit.SECONDS))
                    keys
                }
                olderDone.countDown()
            }

            assertTrue(olderEnteredKeys.await(5, TimeUnit.SECONDS))
            val newerResult = cache.originsFor("dev-overlap", newerRecord) { keys }
            newerInstalled.countDown()

            assertTrue(olderDone.await(5, TimeUnit.SECONDS))
            olderThread.join(5_000)

            assertEquals(1, newerResult.size)
            // Older call must not build proxies for old.example or close/replace new.example's proxies.
            assertEquals(listOf("https://new.example"), createdEndpoints)
            assertEquals(newerResult, olderResult)
            // Subsequent call with newerRecord hits the still-open cached proxy without rebuilding.
            assertEquals(newerResult, cache.originsFor("dev-overlap", newerRecord) { keys })
            assertEquals(listOf("https://new.example"), createdEndpoints)
        } finally {
            cache.closeAll()
        }
    }

    @Test
    fun relayProxyAcceptsIpv4LoopbackConnections() {
        val (dialKey, tunnelKey) = testKeys()
        val identity = Tunnel.Identity.fromBytes(Base64Url.decode(randomIdentityB64())!!)
        val proxy = RelayProxy(
            relayEndpoint = "https://relay.example",
            routeBytes = ByteArray(32) { 7 },
            listenerIdentity = identity,
            dialKey = dialKey,
            tunnelLocalKey = tunnelKey,
        )
        try {
            assertTrue(proxy.origin.startsWith("https://127.0.0.1:"))
            java.net.Socket("127.0.0.1", proxy.port).use { sock ->
                assertTrue(sock.isConnected)
            }
        } finally {
            proxy.close()
        }
    }

    @Test
    fun relayProxySpeaksChallengeOkProtocolRetriesOfflinePairingAndSwitchesToSessionKey() {
        val (dialKey, tunnelKey) = testKeys()
        val pairingSecret = ByteArray(32) { (it + 1).toByte() }
        val expectedPairingPub = Base64Url.encode(RelayProof.pairingDialKey(pairingSecret).compressedPublicBytes)
        val expectedSessionPub = Base64Url.encode(dialKey.compressedPublicBytes)
        val routeBytes = ByteArray(32) { 9 }
        val identity = Tunnel.Identity.fromBytes(Base64Url.decode(randomIdentityB64())!!)

        val seenKeys = java.util.Collections.synchronizedList(mutableListOf<String>())
        val firstHandshakeReceived = CountDownLatch(1)
        val secondDialKeyReceived = CountDownLatch(1)

        // Minimal RFC 6455 WebSocket mock relay server on IPv4 loopback.
        val server = java.net.ServerSocket(0, 8, java.net.InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1)))
        val attemptCounter = java.util.concurrent.atomic.AtomicInteger(0)
        val serverThread = thread {
            try {
                while (!server.isClosed) {
                    val client = try {
                        server.accept()
                    } catch (_: Exception) {
                        break
                    }
                    thread {
                        client.use { s ->
                            val input = s.getInputStream()
                            val output = s.getOutputStream()
                            val headerBuf = StringBuilder()
                            while (!headerBuf.endsWith("\r\n\r\n")) {
                                val b = input.read()
                                if (b < 0) return@use
                                headerBuf.append(b.toChar())
                            }
                            val wsKey = Regex("(?i)Sec-WebSocket-Key:\\s*([^\r\n]+)")
                                .find(headerBuf)?.groupValues?.get(1)?.trim() ?: return@use
                            val accept = java.util.Base64.getEncoder().encodeToString(
                                java.security.MessageDigest.getInstance("SHA-1")
                                    .digest((wsKey + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").toByteArray()),
                            )
                            output.write(
                                (
                                    "HTTP/1.1 101 Switching Protocols\r\n" +
                                        "Upgrade: websocket\r\n" +
                                        "Connection: Upgrade\r\n" +
                                        "Sec-WebSocket-Accept: $accept\r\n\r\n"
                                    ).toByteArray(),
                            )
                            output.flush()

                            val nonce = Base64Url.encode(ByteArray(32) { 0x33 })
                            writeWsFrame(output, 0x1, """{"t":"challenge","nonce":"$nonce","version":1}""".toByteArray())

                            val (op1, helloBytes) = readWsFrame(input) ?: return@use
                            assertEquals(0x1, op1)
                            val hello = org.sheprd.model.SheprdJson.decodeFromString(
                                RelayProof.Hello.serializer(),
                                helloBytes.decodeToString(),
                            )
                            seenKeys.add(hello.key)

                            when (attemptCounter.incrementAndGet()) {
                                1 -> {
                                    // First pairing attempt sees transient offline while desktop publishes offer.
                                    writeWsFrame(output, 0x1, """{"t":"status","status":"offline"}""".toByteArray())
                                }
                                2 -> {
                                    // Retry succeeds with "ok"; proxy must immediately send binary tunnel frame.
                                    writeWsFrame(output, 0x1, """{"t":"status","status":"ok"}""".toByteArray())
                                    val (op2, frameBytes) = readWsFrame(input) ?: return@use
                                    if (op2 == 0x2 && frameBytes.isNotEmpty()) {
                                        firstHandshakeReceived.countDown()
                                    }
                                }
                                else -> {
                                    // Subsequent connection after pairing consumed must use regular session dialKey.
                                    secondDialKeyReceived.countDown()
                                    writeWsFrame(output, 0x1, """{"t":"status","status":"offline"}""".toByteArray())
                                }
                            }
                        }
                    }
                }
            } catch (_: Exception) {}
        }

        val proxy = RelayProxy(
            relayEndpoint = "http://127.0.0.1:${server.localPort}",
            routeBytes = routeBytes,
            listenerIdentity = identity,
            dialKey = dialKey,
            tunnelLocalKey = tunnelKey,
            pairingSecret = pairingSecret,
        )
        try {
            // Connection 1: pairing dial retries after "offline" and sends tunnel handshake on "ok".
            val s1 = java.net.Socket("127.0.0.1", proxy.port)
            assertTrue("Pairing handshake frame must be sent after retry", firstHandshakeReceived.await(5, TimeUnit.SECONDS))
            s1.close()

            // Connection 2: pairing dial is now consumed, so proxy must dial with the regular session dialKey.
            val s2 = java.net.Socket("127.0.0.1", proxy.port)
            assertTrue("Second connection must dial with session key", secondDialKeyReceived.await(5, TimeUnit.SECONDS))
            s2.close()

            assertEquals(listOf(expectedPairingPub, expectedPairingPub, expectedSessionPub), seenKeys.take(3))
        } finally {
            proxy.close()
            server.close()
            serverThread.join(2_000)
        }
    }

    private fun writeWsFrame(out: java.io.OutputStream, opcode: Int, payload: ByteArray) {
        out.write(0x80 or opcode)
        when {
            payload.size < 126 -> out.write(payload.size)
            payload.size <= 0xFFFF -> {
                out.write(126)
                out.write((payload.size shr 8) and 0xFF)
                out.write(payload.size and 0xFF)
            }
            else -> error("Payload too large for test helper")
        }
        out.write(payload)
        out.flush()
    }

    private fun readWsFrame(input: java.io.InputStream): Pair<Int, ByteArray>? {
        val b0 = input.read()
        if (b0 < 0) return null
        val b1 = input.read()
        if (b1 < 0) return null
        val opcode = b0 and 0x0F
        val masked = (b1 and 0x80) != 0
        var len = b1 and 0x7F
        if (len == 126) {
            len = (input.read() shl 8) or input.read()
        } else if (len == 127) {
            var l = 0L
            repeat(8) { l = (l shl 8) or input.read().toLong() }
            len = l.toInt()
        }
        val mask = if (masked) ByteArray(4).also { readFully(input, it) } else null
        val payload = ByteArray(len).also { readFully(input, it) }
        if (mask != null) {
            for (i in payload.indices) {
                payload[i] = (payload[i].toInt() xor mask[i % 4].toInt()).toByte()
            }
        }
        return opcode to payload
    }

    private fun readFully(input: java.io.InputStream, buf: ByteArray) {
        var off = 0
        while (off < buf.size) {
            val n = input.read(buf, off, buf.size - off)
            if (n < 0) throw java.io.EOFException()
            off += n
        }
    }
}
