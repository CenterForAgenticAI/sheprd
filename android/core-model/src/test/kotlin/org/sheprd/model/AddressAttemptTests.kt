package org.sheprd.model

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Test
import java.io.EOFException
import java.io.IOException
import java.io.InterruptedIOException
import java.net.ConnectException
import java.net.SocketException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import javax.net.ssl.SSLHandshakeException

class AddressAttemptTests {
    private fun reason(error: Throwable) = AddressAttempt.reason(error)

    @Test
    fun networkErrorsReadInAFewWords() {
        assertEquals("Timed out", reason(SocketTimeoutException("connect timed out")))
        assertEquals("Timed out", reason(InterruptedIOException("timeout")))
        assertEquals("Refused", reason(ConnectException("Failed to connect to /192.168.1.4:8443")))
        assertEquals("Name not found", reason(UnknownHostException("Unable to resolve host \"m4max.local\"")))
        assertEquals(
            "No network",
            reason(ConnectException("Failed to connect").apply { initCause(SocketException("connect failed: ENETUNREACH (Network is unreachable)")) }),
        )
        assertEquals("Certificate refused", reason(SSLHandshakeException("Handshake failed")))
        assertEquals("Connection lost", reason(SocketException("Connection reset")))
        assertEquals("Connection lost", reason(EOFException()))
        assertEquals("Connection lost", reason(IOException("unexpected end of stream on https://100.64.0.2:8443/...")))
        assertEquals("HTTP 502", reason(IOException("HTTP 502")))
    }

    @Test
    fun aMismatchedFingerprintIsAnotherComputer() {
        val handshake = SSLHandshakeException("Handshake failed").apply {
            initCause(FingerprintMismatchException("Server CA does not match pinned fingerprint ab12"))
        }
        assertEquals(AddressAttempt.ANOTHER_COMPUTER, reason(handshake))
    }

    @Test
    fun aRaceMarksEveryCandidateTryingAndForgetsOlderReports() {
        val before = AddressAttempts()
            .record("https://old:1", AddressAttempt.Failed("Refused"))
            .record("https://a:1", AddressAttempt.Failed("Timed out"))
        val raced = before.race(listOf("https://a:1", "https://b:1"))
        assertEquals(
            mapOf("https://a:1" to AddressAttempt.Trying, "https://b:1" to AddressAttempt.Trying),
            raced.byKey,
        )
    }

    @Test
    fun goingOnlineDropsTheAddressesStillTrying() {
        val attempts = AddressAttempts()
            .race(listOf("https://a:1", "https://b:1", "https://c:1"))
            .record("https://a:1", AddressAttempt.Failed("Refused"))
            .record("https://b:1", AddressAttempt.Answered)
        val settled = attempts.settle()
        assertEquals(
            mapOf("https://a:1" to AddressAttempt.Failed("Refused"), "https://b:1" to AddressAttempt.Answered),
            settled.byKey,
        )
        assertSame(settled, settled.settle())
    }

    @Test
    fun recordingTheSameAttemptWritesNothing() {
        val store = LinkAttempts()
        store.update("pc") { it.record("https://a:1", AddressAttempt.Trying) }
        val first = store.state.value
        store.update("pc") { it.record("https://a:1", AddressAttempt.Trying) }
        assertSame(first, store.state.value)
        store.forget("pc")
        assertNull(store.state.value["pc"])
    }

    @Test
    fun aDialReportsEachAddressUntilOneAnswers() = runBlocking {
        val store = LinkAttempts()
        val opened = dialInOrder(
            candidates = listOf("https://a:1" to "https://a:1", "https://b:1" to "https://b:1", "https://c:1" to "https://c:1"),
            update = { store.update("pc", it) },
        ) { origin ->
            if (origin == "https://a:1") throw ConnectException("Failed to connect")
            origin
        }
        assertEquals("https://b:1", opened)
        val attempts = store.state.value.getValue("pc")
        assertEquals(AddressAttempt.Failed("Refused"), attempts["https://a:1"])
        assertEquals(AddressAttempt.Answered, attempts["https://b:1"])
        assertEquals(AddressAttempt.Trying, attempts["https://c:1"])
        store.update("pc") { it.settle() }
        assertNull(store.state.value.getValue("pc")["https://c:1"])
    }

    @Test
    fun relayProxiesShareOneReportAndAFinalFailureStops() = runBlocking {
        val store = LinkAttempts()
        val relay = AddressAttempts.RELAY
        val candidates = listOf(relay to "https://127.0.0.1:1", relay to "https://127.0.0.1:2", "https://z:1" to "https://z:1")
        val tried = mutableListOf<String>()
        val error = assertThrows(IllegalStateException::class.java) {
            runBlocking {
                dialInOrder(candidates, { store.update("pc", it) }, isFinal = { it is IllegalStateException }) { origin ->
                    tried += origin
                    if (origin.endsWith(":1")) throw SocketTimeoutException("timeout")
                    throw IllegalStateException("revoked")
                }
            }
        }
        assertEquals("revoked", error.message)
        assertEquals(listOf("https://127.0.0.1:1", "https://127.0.0.1:2"), tried)
        assertEquals(AddressAttempt.Failed("revoked"), store.state.value.getValue("pc")[relay])
    }

    @Test
    fun aCancelledDialReportsNothingMore() = runBlocking {
        val store = LinkAttempts()
        assertThrows(CancellationException::class.java) {
            runBlocking {
                dialInOrder(listOf("https://a:1" to "https://a:1"), { store.update("pc", it) }) {
                    throw CancellationException("another address won")
                }
            }
        }
        assertEquals(AddressAttempt.Trying, store.state.value.getValue("pc")["https://a:1"])
    }
}
