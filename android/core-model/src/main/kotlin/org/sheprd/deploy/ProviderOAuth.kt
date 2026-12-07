package org.sheprd.deploy

import java.io.ByteArrayOutputStream
import java.net.URI
import java.net.URLDecoder
import java.net.URLEncoder
import java.util.zip.GZIPOutputStream

sealed class ProviderOAuthAvailability {
    data object Ready : ProviderOAuthAvailability()
    data class NeedsClientId(
        val appsUrl: String,
        val redirectUri: String,
    ) : ProviderOAuthAvailability()
    data object Unsupported : ProviderOAuthAvailability()
}

sealed class ProviderPendingOAuth {
    abstract val provider: ServerProvider
    abstract val authorizeUrl: String

    data class DigitalOcean(val pending: DigitalOceanPendingOAuth) : ProviderPendingOAuth() {
        override val provider: ServerProvider = ServerProvider.DIGITALOCEAN
        override val authorizeUrl: String = pending.authorizeUrl
    }

    data class Linode(
        val clientId: String,
        val state: String,
        override val authorizeUrl: String,
    ) : ProviderPendingOAuth() {
        override val provider: ServerProvider = ServerProvider.LINODE
    }

    data class Vultr(
        val clientId: String,
        val redirectUri: String,
        val state: String,
        val codeVerifier: String,
        override val authorizeUrl: String,
    ) : ProviderPendingOAuth() {
        override val provider: ServerProvider = ServerProvider.VULTR
    }
}

object ServerProviderOAuth {
    const val LINODE_BUILTIN_CLIENT_ID: String = ""
    const val VULTR_BUILTIN_CLIENT_ID: String = ""

    const val LINODE_BASE_URL: String = "https://login.linode.com"
    const val LINODE_SCOPE: String = "linodes:read_write account:read_only"
    const val LINODE_MOBILE_REDIRECT_URI: String = "herdr-remote://oauth/linode"

    const val VULTR_BASE_URL: String = "https://login.vultr.com"
    const val VULTR_SCOPE: String = "openid offline_access"
    const val VULTR_MOBILE_REDIRECT_URI: String = "herdr-remote://oauth/vultr"

    fun clientId(provider: ServerProvider): String? {
        val raw = when (provider) {
            ServerProvider.LINODE -> System.getenv("SHEPRD_LINODE_OAUTH_CLIENT_ID")
                ?.trim()?.takeIf { it.isNotEmpty() } ?: LINODE_BUILTIN_CLIENT_ID
            ServerProvider.VULTR -> System.getenv("SHEPRD_VULTR_OAUTH_CLIENT_ID")
                ?.trim()?.takeIf { it.isNotEmpty() } ?: VULTR_BUILTIN_CLIENT_ID
            ServerProvider.DIGITALOCEAN, ServerProvider.HETZNER -> ""
        }
        return raw.trim().takeIf { it.isNotEmpty() }
    }

    fun availability(provider: ServerProvider): ProviderOAuthAvailability = when (provider) {
        ServerProvider.DIGITALOCEAN -> ProviderOAuthAvailability.Ready
        ServerProvider.HETZNER -> ProviderOAuthAvailability.Unsupported
        ServerProvider.LINODE -> if (clientId(provider) != null) {
            ProviderOAuthAvailability.Ready
        } else {
            ProviderOAuthAvailability.NeedsClientId(
                appsUrl = "https://cloud.linode.com/profile/clients",
                redirectUri = LINODE_MOBILE_REDIRECT_URI,
            )
        }
        ServerProvider.VULTR -> if (clientId(provider) != null) {
            ProviderOAuthAvailability.Ready
        } else {
            ProviderOAuthAvailability.NeedsClientId(
                appsUrl = "https://my.vultr.com/settings/#settingsapi",
                redirectUri = VULTR_MOBILE_REDIRECT_URI,
            )
        }
    }

    fun buildLinodeAuthorizeUrl(
        clientId: String,
        redirectUri: String = LINODE_MOBILE_REDIRECT_URI,
        state: String,
        baseUrl: String = LINODE_BASE_URL,
    ): String {
        val q = listOf(
            "response_type" to "token",
            "client_id" to clientId,
            "redirect_uri" to redirectUri,
            "scopes" to LINODE_SCOPE,
            "state" to state,
        ).joinToString("&") { (k, v) -> "${enc(k)}=${enc(v)}" }
        return "${baseUrl.trimEnd('/')}/oauth/authorize?$q"
    }

    fun parseLinodeCallback(
        callbackUrl: String,
        clientId: String,
        expectedState: String,
    ): DigitalOceanOAuthTokens {
        val fragment = URI(callbackUrl).rawFragment.orEmpty()
        val params = parseFormEncoded(fragment)
        if (params["state"] != expectedState) {
            throw IllegalArgumentException("Linode sign-in state mismatch. Please try again.")
        }
        params["error"]?.let { err ->
            throw IllegalArgumentException(params["error_description"] ?: err)
        }
        val token = params["access_token"]?.takeIf { it.isNotBlank() }
            ?: throw IllegalArgumentException("Linode did not return an access token.")
        val expiresAt = params["expires_in"]?.toLongOrNull()?.let {
            (System.currentTimeMillis() / 1000L) + it
        }
        return DigitalOceanOAuthTokens(
            clientId = clientId,
            accessToken = token,
            refreshToken = null,
            expiresAtUnix = expiresAt,
        )
    }

    fun buildVultrAuthorizeUrl(
        clientId: String,
        redirectUri: String = VULTR_MOBILE_REDIRECT_URI,
        state: String,
        codeChallenge: String,
        baseUrl: String = VULTR_BASE_URL,
    ): String {
        val q = listOf(
            "response_type" to "code",
            "client_id" to clientId,
            "redirect_uri" to redirectUri,
            "scope" to VULTR_SCOPE,
            "state" to state,
            "code_challenge" to codeChallenge,
            "code_challenge_method" to "S256",
        ).joinToString("&") { (k, v) -> "${enc(k)}=${enc(v)}" }
        return "${baseUrl.trimEnd('/')}/oauth/authorize?$q"
    }

    fun gzipCloudInit(yaml: String): ByteArray {
        val out = ByteArrayOutputStream()
        GZIPOutputStream(out).use { gz ->
            gz.write(yaml.toByteArray(Charsets.UTF_8))
        }
        return out.toByteArray()
    }

    private fun parseFormEncoded(raw: String): Map<String, String> =
        raw.split('&')
            .filter { it.isNotEmpty() }
            .mapNotNull { pair ->
                val idx = pair.indexOf('=')
                if (idx <= 0) return@mapNotNull null
                val k = URLDecoder.decode(pair.substring(0, idx), "UTF-8")
                val v = URLDecoder.decode(pair.substring(idx + 1), "UTF-8")
                k to v
            }
            .toMap()

    private fun enc(value: String): String =
        URLEncoder.encode(value, "UTF-8").replace("+", "%20")
}
