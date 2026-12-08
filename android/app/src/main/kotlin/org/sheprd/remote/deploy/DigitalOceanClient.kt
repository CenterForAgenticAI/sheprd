package org.sheprd.remote.deploy

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import okhttp3.FormBody
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.sheprd.deploy.DigitalOceanCatalog
import org.sheprd.deploy.DigitalOceanConstants
import org.sheprd.deploy.DigitalOceanOAuth
import org.sheprd.deploy.DigitalOceanOAuthTokens
import org.sheprd.deploy.DigitalOceanSshKey
import org.sheprd.deploy.DropletRegion
import org.sheprd.deploy.DropletSize
import org.sheprd.deploy.DropletSummary
import org.sheprd.deploy.ServerBootstrapInfo
import org.sheprd.deploy.ServerBootstrapStatus
import org.sheprd.model.SheprdJson
import java.io.File
import java.net.InetAddress
import java.net.URI
import java.net.UnknownHostException
import java.security.KeyStore
import java.util.concurrent.TimeUnit
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

class DigitalOceanApiException(message: String) : Exception(message)

/**
 * Encrypted Android Keystore AES-256-GCM storage for the user's DigitalOcean
 * API token (same pattern as [org.sheprd.remote.net.RelayManager]).
 */
class DigitalOceanTokenStore(context: Context) {
    private val file = File(context.filesDir, "digitalocean_token.enc")

    fun load(): String? = runCatching {
        if (!file.exists()) return null
        val blob = file.readBytes()
        if (blob.size <= 12) return null
        val iv = blob.copyOfRange(0, 12)
        val ciphertext = blob.copyOfRange(12, blob.size)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(), GCMParameterSpec(128, iv))
        String(cipher.doFinal(ciphertext), Charsets.UTF_8).trim().ifEmpty { null }
    }.getOrNull()

    fun save(token: String) {
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
        val iv = cipher.iv
        val encrypted = cipher.doFinal(token.trim().toByteArray(Charsets.UTF_8))
        val tmp = File(file.parentFile, "${file.name}.tmp")
        tmp.writeBytes(iv + encrypted)
        tmp.renameTo(file)
    }

    fun clear() {
        runCatching { file.delete() }
    }

    private fun getOrCreateKey(): SecretKey {
        val ks = KeyStore.getInstance(ANDROID_KEYSTORE).apply { load(null) }
        (ks.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, ANDROID_KEYSTORE)
        gen.init(
            KeyGenParameterSpec.Builder(
                KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return gen.generateKey()
    }

    companion object {
        private const val ANDROID_KEYSTORE = "AndroidKeyStore"
        private const val KEY_ALIAS = "sheprd-digitalocean-token-aes"
    }
}

/**
 * OkHttp HTTPS client for DigitalOcean API v2 and the droplet's authenticated
 * `/bootstrap/info` endpoint.
 */
class DigitalOceanClient(
    private val baseUrl: String = DigitalOceanConstants.API_BASE,
) {
    private val http = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(25, TimeUnit.SECONDS)
        .writeTimeout(25, TimeUnit.SECONDS)
        .followRedirects(false)
        .build()

    private val jsonMedia = "application/json; charset=utf-8".toMediaType()

    suspend fun fetchCatalog(token: String): DigitalOceanCatalog = withContext(Dispatchers.IO) {
        val tok = cleanToken(token)
        val sizes = SheprdJson.decodeFromString<SizesResponse>(get("/sizes?per_page=200", tok)).sizes
        val regions = SheprdJson.decodeFromString<RegionsResponse>(get("/regions?per_page=200", tok))
            .regions
            .filter { it.available }
            .sortedBy { it.slug }
            .ifEmpty { DropletRegion.defaults }
        val keys = runCatching {
            SheprdJson.decodeFromString<KeysResponse>(get("/account/keys?per_page=200", tok)).sshKeys
        }.getOrDefault(emptyList())
        val droplets = runCatching {
            SheprdJson.decodeFromString<DropletsResponse>(
                get("/droplets?tag_name=${DigitalOceanConstants.SERVER_TAG}&per_page=100", tok),
            ).droplets.map { it.toSummary() }
        }.getOrDefault(emptyList())

        DigitalOceanCatalog(sizes = sizes, regions = regions, sshKeys = keys, droplets = droplets)
    }

    suspend fun createDroplet(
        token: String,
        name: String,
        region: String,
        size: String,
        sshKeys: List<Long>,
        userData: String,
    ): DropletSummary = withContext(Dispatchers.IO) {
        val tok = cleanToken(token)
        val body = SheprdJson.encodeToString(
            CreateDropletBody(
                name = name,
                region = region,
                size = size,
                image = DigitalOceanConstants.DROPLET_IMAGE,
                monitoring = true,
                tags = listOf(DigitalOceanConstants.SERVER_TAG, DigitalOceanConstants.RELAY_TAG),
                sshKeys = sshKeys,
                userData = userData,
            ),
        )
        val raw = post("/droplets", body, tok)
        SheprdJson.decodeFromString<DropletResponse>(raw).droplet.toSummary()
    }

    suspend fun getDroplet(token: String, id: Long): DropletSummary = withContext(Dispatchers.IO) {
        val tok = cleanToken(token)
        val raw = get("/droplets/$id", tok)
        SheprdJson.decodeFromString<DropletResponse>(raw).droplet.toSummary()
    }

    suspend fun destroyDroplet(token: String, id: Long) = withContext(Dispatchers.IO) {
        val tok = cleanToken(token)
        val req = Request.Builder()
            .url("${baseUrl.trimEnd('/')}/droplets/$id")
            .header("Authorization", "Bearer $tok")
            .delete()
            .build()
        http.newCall(req).execute().use { resp ->
            if (resp.code == 204 || resp.code == 200 || resp.code == 404) return@withContext
            throw apiError(resp.code, resp.body?.string().orEmpty())
        }
    }

    suspend fun waitForPublicIp(token: String, dropletId: Long): DropletSummary {
        repeat(60) {
            val droplet = getDroplet(token, dropletId)
            if (droplet.status == "active" && droplet.ipv4 != null) return droplet
            delay(3_000)
        }
        throw DigitalOceanApiException("The droplet did not receive a public IP address in time.")
    }

    suspend fun pollBootstrap(
        relayUrl: String,
        bootstrapSecret: String,
        expectedIp: String? = null,
        onRelayUp: () -> Unit,
        onStatus: (ServerBootstrapStatus) -> Unit = {},
    ): ServerBootstrapInfo {
        val base = relayUrl.trimEnd('/')
        val host = runCatching { URI(base).host }.getOrNull().orEmpty()
        val authHeader = "Bearer $bootstrapSecret"
        var relaySeen = false
        var lastStatus: ServerBootstrapStatus? = null
        repeat(140) {
            if (expectedIp != null && host.isNotEmpty()) {
                val dnsOk = withContext(Dispatchers.IO) {
                    val addrs = try {
                        InetAddress.getAllByName(host)
                    } catch (_: UnknownHostException) {
                        return@withContext false
                    }
                    if (addrs.isEmpty()) return@withContext false
                    val bad = addrs.firstOrNull { it.hostAddress != expectedIp }
                    if (bad != null) {
                        throw DigitalOceanApiException(
                            "DNS for $host resolved to ${bad.hostAddress}, expected droplet IP $expectedIp.",
                        )
                    }
                    true
                }
                if (!dnsOk) {
                    delay(3_000)
                    return@repeat
                }
            }
            val parsed = withContext(Dispatchers.IO) {
                val infoReq = Request.Builder()
                    .url("$base/bootstrap/info")
                    .header("Authorization", authHeader)
                    .get()
                    .build()
                runCatching {
                    http.newCall(infoReq).execute().use { resp ->
                        if (resp.code != 200) return@use null
                        val body = resp.body?.string().orEmpty()
                        val info = SheprdJson.decodeFromString<ServerBootstrapInfo>(body)
                        if (info.route.isNotEmpty() && info.identity.isNotEmpty() && info.fingerprint.isNotEmpty()) {
                            info
                        } else {
                            null
                        }
                    }
                }.getOrNull()
            }
            if (parsed != null) return parsed

            val status = withContext(Dispatchers.IO) {
                val statusReq = Request.Builder()
                    .url("$base/bootstrap/status")
                    .header("Authorization", authHeader)
                    .get()
                    .build()
                runCatching {
                    http.newCall(statusReq).execute().use { resp ->
                        if (resp.code != 200) return@use null
                        val body = resp.body?.string().orEmpty()
                        SheprdJson.decodeFromString<ServerBootstrapStatus>(body)
                    }
                }.getOrNull()
            }
            if (status != null) {
                if (status.phase == "failed") {
                    val detail = status.error?.trim()?.takeIf { it.isNotEmpty() }
                        ?: status.message.trim().takeIf { it.isNotEmpty() }
                        ?: "cloud-init reported a failure"
                    throw DigitalOceanApiException("Server setup failed: $detail")
                }
                if (lastStatus != status) {
                    lastStatus = status
                    onStatus(status)
                }
            }

            withContext(Dispatchers.IO) {
                if (!relaySeen) {
                    val healthReq = Request.Builder().url("$base/healthz").get().build()
                    runCatching {
                        http.newCall(healthReq).execute().use { resp ->
                            if (resp.code == 200 && resp.body?.string()?.trim() == "ok") {
                                relaySeen = true
                                onRelayUp()
                            }
                        }
                    }
                }
            }
            delay(3_000)
        }
        throw DigitalOceanApiException("The server did not finish bootstrapping in time.")
    }

    fun cleanToken(raw: String): String {
        val trimmed = raw.trim()
        if (trimmed.isEmpty() || trimmed.length > 512 || trimmed.any { it.isWhitespace() }) {
            throw DigitalOceanApiException("Enter a valid DigitalOcean API token.")
        }
        return trimmed
    }

    private fun get(path: String, token: String): String {
        val req = Request.Builder()
            .url("${baseUrl.trimEnd('/')}$path")
            .header("Authorization", "Bearer $token")
            .get()
            .build()
        http.newCall(req).execute().use { resp ->
            val body = resp.body?.string().orEmpty()
            if (resp.code !in 200..299) throw apiError(resp.code, body)
            return body
        }
    }

    private fun post(path: String, bodyJson: String, token: String): String {
        val req = Request.Builder()
            .url("${baseUrl.trimEnd('/')}$path")
            .header("Authorization", "Bearer $token")
            .post(bodyJson.toRequestBody(jsonMedia))
            .build()
        http.newCall(req).execute().use { resp ->
            val body = resp.body?.string().orEmpty()
            if (resp.code !in 200..299) throw apiError(resp.code, body)
            return body
        }
    }

    private fun apiError(status: Int, body: String): DigitalOceanApiException {
        if (status == 401 || status == 403) {
            return DigitalOceanApiException("DigitalOcean rejected the API token. Check Read & Write scopes.")
        }
        val msg = runCatching { SheprdJson.decodeFromString<ErrorBody>(body).message }
            .getOrNull()
            ?.takeIf { it.isNotBlank() }
            ?: "HTTP $status"
        return DigitalOceanApiException("DigitalOcean error ($status): $msg")
    }

    @Serializable private data class ErrorBody(val message: String? = null)
    @Serializable private data class SizesResponse(val sizes: List<DropletSize> = emptyList())
    @Serializable private data class RegionsResponse(val regions: List<DropletRegion> = emptyList())
    @Serializable private data class KeysResponse(@SerialName("ssh_keys") val sshKeys: List<DigitalOceanSshKey> = emptyList())
    @Serializable private data class DropletsResponse(val droplets: List<RawDroplet> = emptyList())
    @Serializable private data class DropletResponse(val droplet: RawDroplet)

    @Serializable
    private data class CreateDropletBody(
        val name: String,
        val region: String,
        val size: String,
        val image: String,
        val monitoring: Boolean,
        val tags: List<String>,
        @SerialName("ssh_keys") val sshKeys: List<Long>,
        @SerialName("user_data") val userData: String,
    )

    @Serializable
    private data class RawDroplet(
        val id: Long,
        val name: String,
        val status: String,
        val memory: Int = 0,
        val vcpus: Int = 0,
        @SerialName("size_slug") val sizeSlug: String = "",
        @SerialName("created_at") val createdAt: String = "",
        val region: RawRegion? = null,
        val networks: RawNetworks? = null,
    ) {
        @Serializable data class RawRegion(val slug: String)
        @Serializable data class RawNetworks(val v4: List<RawNet> = emptyList())
        @Serializable data class RawNet(@SerialName("ip_address") val ipAddress: String, val type: String)

        fun toSummary(): DropletSummary = DropletSummary(
            id = id,
            name = name,
            status = status,
            region = region?.slug.orEmpty(),
            sizeSlug = sizeSlug,
            vcpus = vcpus,
            memoryMb = memory,
            ipv4 = networks?.v4?.firstOrNull { it.type == "public" }?.ipAddress,
            createdAt = createdAt,
        )
    }

    /** Registers a public PKCE DigitalOcean OAuth client via RFC 7591. */
    suspend fun registerPublicOAuthClient(
        redirectUri: String = DigitalOceanOAuth.MOBILE_REDIRECT_URI,
    ): String = withContext(Dispatchers.IO) {
        val bodyJson = SheprdJson.encodeToString(
            OAuthRegisterBody(
                clientName = "Sheprd",
                redirectUris = listOf(redirectUri),
                grantTypes = listOf("authorization_code", "refresh_token"),
                responseTypes = listOf("code"),
                tokenEndpointAuthMethod = "none",
            ),
        )
        val req = Request.Builder()
            .url("${DigitalOceanOAuth.BASE_URL}/v1/oauth/register")
            .header("Accept", "application/json")
            .header("User-Agent", "Sheprd/1")
            .post(bodyJson.toRequestBody("application/json; charset=utf-8".toMediaType()))
            .build()
        http.newCall(req).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) {
                throw DigitalOceanApiException("DigitalOcean OAuth registration failed (HTTP ${resp.code})")
            }
            val parsed = SheprdJson.decodeFromString<OAuthRegisterResponse>(raw)
            if (parsed.clientId.isBlank()) {
                throw DigitalOceanApiException("DigitalOcean OAuth registration omitted client_id")
            }
            parsed.clientId
        }
    }

    suspend fun exchangeOAuthCode(
        clientId: String,
        code: String,
        redirectUri: String,
        codeVerifier: String,
    ): DigitalOceanOAuthTokens = postOAuthTokenForm(
        clientId = clientId,
        form = FormBody.Builder()
            .add("grant_type", "authorization_code")
            .add("client_id", clientId)
            .add("code", code)
            .add("redirect_uri", redirectUri)
            .add("code_verifier", codeVerifier)
            .build(),
    )

    suspend fun refreshOAuthToken(
        clientId: String,
        refreshToken: String,
    ): DigitalOceanOAuthTokens = postOAuthTokenForm(
        clientId = clientId,
        form = FormBody.Builder()
            .add("grant_type", "refresh_token")
            .add("client_id", clientId)
            .add("refresh_token", refreshToken)
            .build(),
    )

    suspend fun revokeOAuthToken(token: String) = withContext(Dispatchers.IO) {
        runCatching {
            val req = Request.Builder()
                .url("${DigitalOceanOAuth.BASE_URL}/v1/oauth/revoke")
                .header("Authorization", "Bearer $token")
                .header("User-Agent", "Sheprd/1")
                .post(FormBody.Builder().add("token", token).build())
                .build()
            http.newCall(req).execute().close()
        }
    }

    private suspend fun postOAuthTokenForm(
        clientId: String,
        form: FormBody,
    ): DigitalOceanOAuthTokens = withContext(Dispatchers.IO) {
        val req = Request.Builder()
            .url("${DigitalOceanOAuth.BASE_URL}/v1/oauth/token")
            .header("Accept", "application/json")
            .header("User-Agent", "Sheprd/1")
            .post(form)
            .build()
        http.newCall(req).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (!resp.isSuccessful) {
                throw DigitalOceanApiException("DigitalOcean OAuth failed (HTTP ${resp.code})")
            }
            val parsed = SheprdJson.decodeFromString<OAuthTokenResponse>(raw)
            val expiresAt = parsed.expiresIn?.let { (System.currentTimeMillis() / 1000L) + it }
            DigitalOceanOAuthTokens(
                clientId = clientId,
                accessToken = parsed.accessToken,
                refreshToken = parsed.refreshToken?.takeIf { it.isNotBlank() },
                expiresAtUnix = expiresAt,
            )
        }
    }

    @Serializable
    private data class OAuthRegisterBody(
        @SerialName("client_name") val clientName: String,
        @SerialName("redirect_uris") val redirectUris: List<String>,
        @SerialName("grant_types") val grantTypes: List<String>,
        @SerialName("response_types") val responseTypes: List<String>,
        @SerialName("token_endpoint_auth_method") val tokenEndpointAuthMethod: String,
    )

    @Serializable
    private data class OAuthRegisterResponse(
        @SerialName("client_id") val clientId: String = "",
    )

    @Serializable
    private data class OAuthTokenResponse(
        @SerialName("access_token") val accessToken: String,
        @SerialName("refresh_token") val refreshToken: String? = null,
        @SerialName("expires_in") val expiresIn: Long? = null,
    )
}
