package org.sheprd.remote.net

import android.annotation.SuppressLint
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.sheprd.model.SheprdJson
import org.sheprd.nearby.NearbySas
import java.security.SecureRandom
import java.security.cert.X509Certificate
import java.util.concurrent.TimeUnit
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager

/**
 * The two nearby pairing calls over the local network (`/api/nearby/start` and
 * `/api/nearby/reveal`), matching `ios/SheprdRemote/Nearby/NearbyClient.swift`.
 *
 * They run before the phone knows the computer's CA, so this ephemeral client accepts any TLS
 * certificate: nothing here is secret or trusted until the 6-digit SAS code both screens show
 * matches, which authenticates the exchange and the CA fingerprint that `/api/pair/claim` pins.
 * No other call uses this client.
 */
class NearbyClient(host: String, port: Int) {
    val origin: String = "https://${formatHost(host)}:$port"
    private val client: OkHttpClient = buildCodeTrustClient()

    suspend fun exchange(sas: NearbySas): NearbySas.Result {
        val startBody = buildJsonObject { put("public_key", sas.publicKey) }.toString()
        val hello = post<NearbySas.Hello>("/api/nearby/start", startBody)
        val revealBody = buildJsonObject {
            put("session", hello.session)
            put("nonce", sas.nonceText)
        }.toString()
        val reveal = post<NearbySas.Reveal>("/api/nearby/reveal", revealBody)
        return sas.finish(hello, reveal)
    }

    private suspend inline fun <reified T> post(path: String, bodyJson: String): T =
        withContext(Dispatchers.IO) {
            val req = Request.Builder()
                .url(origin + path)
                .post(bodyJson.toRequestBody("application/json".toMediaType()))
                .build()
            client.newCall(req).execute().use { res ->
                val text = res.body?.string().orEmpty()
                if (res.code == 409) {
                    throw IllegalStateException("Open Remote Control → Pair Device on the computer first.")
                }
                if (!res.isSuccessful) {
                    throw RemoteStatusException(res.code, "Computer refused nearby pairing (HTTP ${res.code})")
                }
                SheprdJson.decodeFromString<T>(text)
            }
        }

    companion object {
        fun formatHost(host: String): String {
            val clean = host.substringBefore('%')
            return if (clean.contains(':') && !clean.startsWith('[')) "[$clean]" else clean
        }

        @SuppressLint("CustomX509TrustManager", "TrustAllX509TrustManager")
        private fun buildCodeTrustClient(): OkHttpClient {
            val trustForCode = object : X509TrustManager {
                override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) = Unit
                override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) = Unit
                override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
            }
            val ssl = SSLContext.getInstance("TLS").apply {
                init(null, arrayOf(trustForCode), SecureRandom())
            }
            return OkHttpClient.Builder()
                .sslSocketFactory(ssl.socketFactory, trustForCode)
                .hostnameVerifier { _, _ -> true }
                .followRedirects(false)
                .followSslRedirects(false)
                .connectTimeout(10, TimeUnit.SECONDS)
                .readTimeout(10, TimeUnit.SECONDS)
                .writeTimeout(10, TimeUnit.SECONDS)
                .build()
        }
    }
}
