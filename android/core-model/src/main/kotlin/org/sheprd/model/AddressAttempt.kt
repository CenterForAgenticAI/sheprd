package org.sheprd.model

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import java.io.EOFException
import java.io.InterruptedIOException
import java.net.ConnectException
import java.net.NoRouteToHostException
import java.net.SocketException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import java.security.cert.CertificateException
import javax.net.ssl.SSLException

/**
 * How one address fared in a link's latest dial, so the computer's page can
 * say which address the phone is trying and why the others failed.
 */
sealed interface AddressAttempt {
    /** Its turn in the dial has come or is about to. */
    data object Trying : AddressAttempt

    /** It answered as this computer. */
    data object Answered : AddressAttempt

    /** It did not, in a few words. */
    data class Failed(val reason: String) : AddressAttempt

    companion object {
        const val ANOTHER_COMPUTER = "Another computer answered"

        /** The failure in a few words, for a row on the computer's page. */
        fun reason(error: Throwable): String {
            val chain = generateSequence(error) { it.cause }.take(MAX_CAUSES).toList()
            if (chain.any { it is FingerprintMismatchException }) return ANOTHER_COMPUTER
            if (chain.any { it.message.orEmpty().let { m -> "ENETUNREACH" in m || "Network is unreachable" in m } }) {
                return "No network"
            }
            return chain.firstNotNullOfOrNull(::shortReason)
                ?: error.message?.takeIf { it.isNotBlank() }
                ?: error.javaClass.simpleName
        }

        private fun shortReason(error: Throwable): String? = when {
            error is SocketTimeoutException -> "Timed out"
            // OkHttp's call timeout.
            error is InterruptedIOException && error.message == "timeout" -> "Timed out"
            error is UnknownHostException -> "Name not found"
            error is ConnectException || error is NoRouteToHostException -> "Refused"
            error is SSLException || error is CertificateException -> "Certificate refused"
            error is EOFException || error is SocketException -> "Connection lost"
            "unexpected end of stream" in error.message.orEmpty() -> "Connection lost"
            else -> null
        }

        private const val MAX_CAUSES = 8
    }
}

/** The pinned certificate did not match: some other computer holds that address. */
class FingerprintMismatchException(message: String) : CertificateException(message)

/** Each address's latest attempt for one computer, keyed by origin or [RELAY]. */
data class AddressAttempts(val byKey: Map<String, AddressAttempt> = emptyMap()) {
    operator fun get(key: String): AddressAttempt? = byKey[key]

    /** A new dial: every candidate is trying, and older reports are gone. */
    fun race(keys: Collection<String>): AddressAttempts =
        AddressAttempts(keys.associateWith { AddressAttempt.Trying })

    /** Applies one report; the same value when nothing changed. */
    fun record(key: String, attempt: AddressAttempt): AddressAttempts =
        if (byKey[key] == attempt) this else AddressAttempts(byKey + (key to attempt))

    /** Once the link is up, the addresses still trying were never needed, so they say nothing. */
    fun settle(): AddressAttempts =
        if (byKey.values.none { it == AddressAttempt.Trying }) this
        else AddressAttempts(byKey.filterValues { it != AddressAttempt.Trying })

    companion object {
        /** The key the relay route reports under, whichever relay proxy carried it. */
        const val RELAY = "relay"
    }
}

/**
 * Every computer's address attempts, apart from the machines list so a retry
 * does not recompose the workspace lists. Writes only when a value changes.
 */
class LinkAttempts {
    private val _state = MutableStateFlow<Map<String, AddressAttempts>>(emptyMap())
    val state: StateFlow<Map<String, AddressAttempts>> = _state.asStateFlow()

    fun update(device: String, transform: (AddressAttempts) -> AddressAttempts) {
        _state.update { all ->
            val before = all[device] ?: AddressAttempts()
            val after = transform(before)
            if (after == before) all else all + (device to after)
        }
    }

    fun forget(device: String) {
        _state.update { if (device in it) it - device else it }
    }
}

/**
 * Opens [candidates] (report key to origin) in order until one answers,
 * reporting each attempt through [update]. A failure [isFinal] accepts stops
 * the dial; a cancelled dial reports nothing more.
 */
suspend fun <T> dialInOrder(
    candidates: List<Pair<String, String>>,
    update: ((AddressAttempts) -> AddressAttempts) -> Unit,
    isFinal: (Exception) -> Boolean = { false },
    open: suspend (origin: String) -> T,
): T {
    update { it.race(candidates.map { (key, _) -> key }) }
    var lastError: Exception = IllegalStateException("Computer is offline")
    for ((key, origin) in candidates) {
        // Relay proxies share one key, so the next one says it is trying again.
        update { it.record(key, AddressAttempt.Trying) }
        try {
            val opened = open(origin)
            update { it.record(key, AddressAttempt.Answered) }
            return opened
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            update { it.record(key, AddressAttempt.Failed(AddressAttempt.reason(e))) }
            if (isFinal(e)) throw e
            lastError = e
        }
    }
    throw lastError
}
