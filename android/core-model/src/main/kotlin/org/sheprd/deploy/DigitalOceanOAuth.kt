package org.sheprd.deploy

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import org.sheprd.model.SheprdJson
import java.net.URI
import java.net.URLDecoder
import java.net.URLEncoder
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64

/**
 * DigitalOcean OAuth 2.0 public-client helpers using Dynamic Client
 * Registration (RFC 7591) + PKCE (S256). No client secret or manual app setup
 * is required; tokens refresh silently via `grant_type=refresh_token`.
 */
@Serializable
data class DigitalOceanOAuthTokens(
    @SerialName("client_id") val clientId: String,
    @SerialName("access_token") val accessToken: String,
    @SerialName("refresh_token") val refreshToken: String? = null,
    @SerialName("expires_at_unix") val expiresAtUnix: Long? = null,
) {
    fun isExpiring(nowUnix: Long = System.currentTimeMillis() / 1000L): Boolean {
        val exp = expiresAtUnix ?: return false
        return nowUnix + 300L >= exp
    }
}

@Serializable
sealed class DigitalOceanStoredAuth {
    @Serializable
    @SerialName("oauth")
    data class OAuth(val tokens: DigitalOceanOAuthTokens) : DigitalOceanStoredAuth()

    @Serializable
    @SerialName("personal_token")
    data class PersonalToken(val token: String) : DigitalOceanStoredAuth()

    val bearer: String
        get() = when (this) {
            is OAuth -> tokens.accessToken
            is PersonalToken -> token
        }

    val isOAuth: Boolean
        get() = this is OAuth

    fun encodeStored(): String = SheprdJson.encodeToString(serializer(), this)

    companion object {
        /** Decodes JSON-stored credentials or legacy plain PAT strings. */
        fun decodeStored(raw: String?): DigitalOceanStoredAuth? {
            val trimmed = raw?.trim().orEmpty()
            if (trimmed.isEmpty()) return null
            if (trimmed.startsWith("{")) {
                return runCatching {
                    SheprdJson.decodeFromString(serializer(), trimmed)
                }.getOrNull()
            }
            return PersonalToken(trimmed)
        }
    }
}

data class DigitalOceanPendingOAuth(
    val clientId: String,
    val redirectUri: String,
    val state: String,
    val codeVerifier: String,
    val authorizeUrl: String,
)

object DigitalOceanOAuth {
    const val BASE_URL: String = "https://cloud.digitalocean.com"
    const val MOBILE_REDIRECT_URI: String = "herdr-remote://oauth/digitalocean"
    const val SCOPE: String = "read write"

    private val random = SecureRandom()

    fun randomUrlSafe(byteCount: Int): String {
        val bytes = ByteArray(byteCount)
        random.nextBytes(bytes)
        return Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)
    }

    fun pkceChallenge(verifier: String): String {
        val digest = MessageDigest.getInstance("SHA-256").digest(verifier.toByteArray(Charsets.UTF_8))
        return Base64.getUrlEncoder().withoutPadding().encodeToString(digest)
    }

    fun buildAuthorizeUrl(
        clientId: String,
        redirectUri: String = MOBILE_REDIRECT_URI,
        state: String,
        challenge: String,
        baseUrl: String = BASE_URL,
    ): String {
        fun enc(v: String): String = URLEncoder.encode(v, "UTF-8").replace("+", "%20")
        val base = baseUrl.trimEnd('/')
        return "$base/v1/oauth/authorize" +
            "?response_type=code" +
            "&client_id=${enc(clientId)}" +
            "&redirect_uri=${enc(redirectUri)}" +
            "&scope=${enc(SCOPE)}" +
            "&state=${enc(state)}" +
            "&code_challenge=${enc(challenge)}" +
            "&code_challenge_method=S256"
    }

    fun parseCallback(callbackUrl: String, expectedState: String): Result<String> {
        val uri = runCatching { URI(callbackUrl) }.getOrNull()
            ?: return Result.failure(IllegalArgumentException("Invalid OAuth callback URL."))
        val query = uri.rawQuery.orEmpty()
        val params = query.split("&").mapNotNull { pair ->
            if (pair.isEmpty()) return@mapNotNull null
            val idx = pair.indexOf('=')
            if (idx < 0) {
                URLDecoder.decode(pair, "UTF-8") to ""
            } else {
                URLDecoder.decode(pair.substring(0, idx), "UTF-8") to
                    URLDecoder.decode(pair.substring(idx + 1), "UTF-8")
            }
        }.toMap()
        if (params["state"] != expectedState) {
            return Result.failure(IllegalStateException("DigitalOcean sign-in state mismatch. Please try again."))
        }
        val err = params["error"]
        if (!err.isNullOrBlank()) {
            return Result.failure(IllegalStateException(params["error_description"] ?: err))
        }
        val code = params["code"]
        if (code.isNullOrBlank()) {
            return Result.failure(IllegalStateException("DigitalOcean did not return an authorization code."))
        }
        return Result.success(code)
    }
}
