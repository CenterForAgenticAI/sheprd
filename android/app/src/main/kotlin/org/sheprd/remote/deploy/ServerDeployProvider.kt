package org.sheprd.remote.deploy

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import okhttp3.FormBody
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.sheprd.deploy.DigitalOceanCatalog
import org.sheprd.deploy.DigitalOceanOAuthTokens
import org.sheprd.deploy.DropletSummary
import org.sheprd.deploy.ServerProvider
import org.sheprd.deploy.ServerProviderOAuth
import org.sheprd.deploy.ServerSshKey
import org.sheprd.model.SheprdJson
import org.sheprd.remote.deploy.providers.HetznerProvider
import org.sheprd.remote.deploy.providers.LinodeProvider
import org.sheprd.remote.deploy.providers.VultrProvider
import java.io.File
import java.security.KeyStore
import java.util.concurrent.TimeUnit
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

data class CreateServerSpec(
    val name: String,
    val region: String,
    val size: String,
    val sshKeys: List<ServerSshKey>,
    val userData: String,
)

interface ServerDeployProvider {
    val kind: ServerProvider
    suspend fun fetchCatalog(token: String): DigitalOceanCatalog
    suspend fun createServer(token: String, spec: CreateServerSpec): DropletSummary
    suspend fun getServer(token: String, id: String): DropletSummary
    suspend fun destroyServer(token: String, id: String)

    suspend fun waitForPublicIp(token: String, serverId: String): DropletSummary {
        repeat(60) {
            val server = getServer(token, serverId)
            if (server.isReady) return server
            delay(3_000)
        }
        throw DigitalOceanApiException("The ${kind.instanceNoun} did not receive a public IP address in time.")
    }
}

object ServerDeployProviders {
    fun clientFor(provider: ServerProvider, digitalOcean: DigitalOceanClient): ServerDeployProvider = when (provider) {
        ServerProvider.DIGITALOCEAN -> digitalOcean
        ServerProvider.HETZNER -> HetznerProvider()
        ServerProvider.LINODE -> LinodeProvider()
        ServerProvider.VULTR -> VultrProvider()
    }
}

/**
 * Per-provider Android Keystore AES-256-GCM credential storage. Preserves
 * DigitalOcean's existing `digitalocean_token.enc` file for backwards compat.
 */
class ProviderTokenStore(private val context: Context) {
    private fun fileFor(provider: ServerProvider): File =
        File(context.filesDir, "${provider.id}_token.enc")

    fun load(provider: ServerProvider): String? = runCatching {
        val file = fileFor(provider)
        if (!file.exists()) return null
        val blob = file.readBytes()
        if (blob.size <= 12) return null
        val iv = blob.copyOfRange(0, 12)
        val ciphertext = blob.copyOfRange(12, blob.size)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(), GCMParameterSpec(128, iv))
        String(cipher.doFinal(ciphertext), Charsets.UTF_8).trim().ifEmpty { null }
    }.getOrNull()

    fun save(provider: ServerProvider, value: String) {
        val file = fileFor(provider)
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
        val iv = cipher.iv
        val encrypted = cipher.doFinal(value.trim().toByteArray(Charsets.UTF_8))
        val tmp = File(file.parentFile, "${file.name}.tmp")
        tmp.writeBytes(iv + encrypted)
        tmp.renameTo(file)
    }

    fun clear(provider: ServerProvider) {
        runCatching { fileFor(provider).delete() }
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

/** Shared OkHttp bearer-JSON helper for Hetzner, Linode, and Vultr adapters. */
class ProviderHttp(
    private val baseUrl: String,
    private val providerName: String,
) {
    private val http = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(25, TimeUnit.SECONDS)
        .writeTimeout(25, TimeUnit.SECONDS)
        .followRedirects(false)
        .build()

    private val jsonMedia = "application/json; charset=utf-8".toMediaType()

    fun cleanToken(raw: String): String {
        val trimmed = raw.trim()
        if (trimmed.isEmpty() || trimmed.length > 2048 || trimmed.any { it.isWhitespace() }) {
            throw DigitalOceanApiException("Enter a valid $providerName API token.")
        }
        return trimmed
    }

    fun get(path: String, token: String): String {
        val req = Request.Builder()
            .url("${baseUrl.trimEnd('/')}$path")
            .header("Authorization", "Bearer $token")
            .header("Accept", "application/json")
            .get()
            .build()
        http.newCall(req).execute().use { resp ->
            val body = resp.body?.string().orEmpty()
            if (resp.code !in 200..299) throw apiError(resp.code, body)
            return body
        }
    }

    fun post(path: String, bodyJson: String, token: String): String {
        val req = Request.Builder()
            .url("${baseUrl.trimEnd('/')}$path")
            .header("Authorization", "Bearer $token")
            .header("Accept", "application/json")
            .post(bodyJson.toRequestBody(jsonMedia))
            .build()
        http.newCall(req).execute().use { resp ->
            val body = resp.body?.string().orEmpty()
            if (resp.code !in 200..299) throw apiError(resp.code, body)
            return body
        }
    }

    fun delete(path: String, token: String) {
        val req = Request.Builder()
            .url("${baseUrl.trimEnd('/')}$path")
            .header("Authorization", "Bearer $token")
            .delete()
            .build()
        http.newCall(req).execute().use { resp ->
            if (resp.code == 204 || resp.code == 200 || resp.code == 202 || resp.code == 404) return
            throw apiError(resp.code, resp.body?.string().orEmpty())
        }
    }

    private fun apiError(status: Int, body: String): DigitalOceanApiException {
        if (status == 401 || status == 403) {
            return DigitalOceanApiException("$providerName rejected the credentials. Check permissions and try again.")
        }
        val msg = runCatching {
            val parsed = SheprdJson.decodeFromString<GenericError>(body)
            parsed.message?.takeIf { it.isNotBlank() }
                ?: parsed.error?.takeIf { it.isNotBlank() }
                ?: parsed.errors.firstOrNull()?.reason?.takeIf { it.isNotBlank() }
        }.getOrNull() ?: "HTTP $status"
        return DigitalOceanApiException("$providerName error ($status): $msg")
    }

    @Serializable
    private data class GenericError(
        val message: String? = null,
        val error: String? = null,
        val errors: List<LinodeErr> = emptyList(),
    )

    @Serializable
    private data class LinodeErr(val reason: String? = null)
}

/** Vultr OAuth 2.0 PKCE code exchange + refresh helper. */
class VultrOAuthHttp(
    private val baseUrl: String = ServerProviderOAuth.VULTR_BASE_URL,
) {
    private val http = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(20, TimeUnit.SECONDS)
        .build()

    suspend fun exchangeCode(
        clientId: String,
        code: String,
        redirectUri: String,
        codeVerifier: String,
    ): DigitalOceanOAuthTokens = withContext(Dispatchers.IO) {
        val form = FormBody.Builder()
            .add("grant_type", "authorization_code")
            .add("client_id", clientId)
            .add("code", code)
            .add("redirect_uri", redirectUri)
            .add("code_verifier", codeVerifier)
            .build()
        postToken(clientId, form)
    }

    suspend fun refresh(clientId: String, refreshToken: String): DigitalOceanOAuthTokens =
        withContext(Dispatchers.IO) {
            val form = FormBody.Builder()
                .add("grant_type", "refresh_token")
                .add("client_id", clientId)
                .add("refresh_token", refreshToken)
                .build()
            postToken(clientId, form)
        }

    private fun postToken(clientId: String, form: FormBody): DigitalOceanOAuthTokens {
        val req = Request.Builder()
            .url("${baseUrl.trimEnd('/')}/oauth/token")
            .header("Accept", "application/json")
            .post(form)
            .build()
        http.newCall(req).execute().use { resp ->
            val raw = resp.body?.string().orEmpty()
            if (resp.code !in 200..299) {
                throw DigitalOceanApiException("Vultr OAuth failed (HTTP ${resp.code}).")
            }
            val parsed = SheprdJson.decodeFromString<TokenResp>(raw)
            val expiresAt = parsed.expiresIn?.let { (System.currentTimeMillis() / 1000L) + it }
            return DigitalOceanOAuthTokens(
                clientId = clientId,
                accessToken = parsed.accessToken,
                refreshToken = parsed.refreshToken,
                expiresAtUnix = expiresAt,
            )
        }
    }

    @Serializable
    private data class TokenResp(
        @SerialName("access_token") val accessToken: String,
        @SerialName("refresh_token") val refreshToken: String? = null,
        @SerialName("expires_in") val expiresIn: Long? = null,
    )
}
