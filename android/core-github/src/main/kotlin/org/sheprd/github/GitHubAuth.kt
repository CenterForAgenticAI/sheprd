package org.sheprd.github

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.FormBody
import okhttp3.OkHttpClient
import okhttp3.Request
import org.sheprd.model.SheprdJson
import java.util.concurrent.TimeUnit

/**
 * Sheprd's GitHub App constants & Device Flow OAuth endpoints, matching
 * `ios/SheprdRemoteCore/Sources/SheprdGitHub/DeviceFlow.swift`.
 */
object GitHubDeviceFlow {
    /** Sheprd's official GitHub App client ID (requires no client secret for Device Flow). */
    const val CLIENT_ID = "Iv23liurUcwxPjrdIFYT"
    const val VERIFICATION_URI = "https://github.com/login/device"
    const val INSTALL_URL = "https://github.com/apps/herdr-ui/installations/new"
    const val APPLICATIONS_URL = "https://github.com/settings/apps/authorizations"
}

sealed class DeviceFlowPollResult {
    data object Pending : DeviceFlowPollResult()
    data class SlowDown(val intervalSec: Int? = null) : DeviceFlowPollResult()
    data object Expired : DeviceFlowPollResult()
    data object Denied : DeviceFlowPollResult()
    data class RefreshRejected(val message: String = "GitHub revoked or expired this sign-in.") : DeviceFlowPollResult()
    data class Authorized(
        val accessToken: String,
        val refreshToken: String? = null,
        val expiresInSec: Int? = null,
        val tokenType: String? = null,
    ) : DeviceFlowPollResult()
    data class Failed(val message: String) : DeviceFlowPollResult()
}

@Serializable
private data class OAuthTokenReply(
    @SerialName("access_token") val accessToken: String? = null,
    @SerialName("refresh_token") val refreshToken: String? = null,
    @SerialName("expires_in") val expiresIn: Int? = null,
    @SerialName("token_type") val tokenType: String? = null,
    val error: String? = null,
    @SerialName("error_description") val errorDescription: String? = null,
    val interval: Int? = null,
)

/**
 * Handles GitHub Device Flow authorization, access token renewal, and viewer login lookup.
 */
class GitHubAuthClient(
    private val http: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(20, TimeUnit.SECONDS)
        .build(),
) {
    suspend fun startDeviceFlow(
        clientId: String = GitHubDeviceFlow.CLIENT_ID,
        host: String = "github.com",
    ): DeviceFlowStart = withContext(Dispatchers.IO) {
        val form = FormBody.Builder()
            .add("client_id", clientId)
            .add("scope", "repo")
            .build()
        val req = Request.Builder()
            .url("https://$host/login/device/code")
            .header("Accept", "application/json")
            .post(form)
            .build()
        http.newCall(req).execute().use { res ->
            val body = res.body?.string().orEmpty()
            if (!res.isSuccessful) {
                error("GitHub device flow failed (HTTP ${res.code})")
            }
            SheprdJson.decodeFromString(DeviceFlowStart.serializer(), body)
        }
    }

    suspend fun pollDeviceFlowOnce(
        deviceCode: String,
        clientId: String = GitHubDeviceFlow.CLIENT_ID,
        host: String = "github.com",
    ): DeviceFlowPollResult = withContext(Dispatchers.IO) {
        val form = FormBody.Builder()
            .add("client_id", clientId)
            .add("device_code", deviceCode)
            .add("grant_type", "urn:ietf:params:oauth:grant-type:device_code")
            .build()
        val req = Request.Builder()
            .url("https://$host/login/oauth/access_token")
            .header("Accept", "application/json")
            .post(form)
            .build()
        http.newCall(req).execute().use { res ->
            parseOAuthTokenResponse(res.code, res.body?.string().orEmpty(), refreshing = false)
        }
    }

    suspend fun refreshAccessToken(
        refreshToken: String,
        clientId: String = GitHubDeviceFlow.CLIENT_ID,
        host: String = "github.com",
    ): DeviceFlowPollResult = withContext(Dispatchers.IO) {
        val form = FormBody.Builder()
            .add("client_id", clientId)
            .add("grant_type", "refresh_token")
            .add("refresh_token", refreshToken)
            .build()
        val req = Request.Builder()
            .url("https://$host/login/oauth/access_token")
            .header("Accept", "application/json")
            .post(form)
            .build()
        http.newCall(req).execute().use { res ->
            parseOAuthTokenResponse(res.code, res.body?.string().orEmpty(), refreshing = true)
        }
    }

    suspend fun fetchViewerLogin(token: String, host: String = "github.com"): String =
        withContext(Dispatchers.IO) {
            val url = if (host.equals("github.com", ignoreCase = true)) {
                "https://api.github.com/user"
            } else {
                "https://$host/api/v3/user"
            }
            val req = Request.Builder()
                .url(url)
                .header("Authorization", "Bearer $token")
                .header("Accept", "application/vnd.github+json")
                .get()
                .build()
            http.newCall(req).execute().use { res ->
                val body = res.body?.string().orEmpty()
                if (!res.isSuccessful) error("Could not verify GitHub account (HTTP ${res.code})")
                val obj = SheprdJson.parseToJsonElement(body).jsonObject
                obj["login"]?.jsonPrimitive?.contentOrNull.orEmpty()
            }
        }

    companion object {
        fun parseOAuthTokenResponse(
            statusCode: Int,
            body: String,
            refreshing: Boolean = false,
        ): DeviceFlowPollResult {
            val reply = runCatching {
                SheprdJson.decodeFromString(OAuthTokenReply.serializer(), body)
            }.getOrNull() ?: return DeviceFlowPollResult.Failed(
                if (statusCode == 200) "Unexpected answer from GitHub." else "GitHub returned HTTP $statusCode.",
            )

            return when (reply.error) {
                "authorization_pending" -> DeviceFlowPollResult.Pending
                "slow_down" -> DeviceFlowPollResult.SlowDown(reply.interval)
                "expired_token" -> DeviceFlowPollResult.Expired
                "access_denied" -> DeviceFlowPollResult.Denied
                "bad_refresh_token", "invalid_grant" ->
                    if (refreshing) DeviceFlowPollResult.RefreshRejected()
                    else DeviceFlowPollResult.Expired
                null -> {
                    val token = reply.accessToken?.trim().orEmpty()
                    if (token.isEmpty()) {
                        DeviceFlowPollResult.Failed("GitHub did not return an access token.")
                    } else {
                        DeviceFlowPollResult.Authorized(
                            accessToken = token,
                            refreshToken = reply.refreshToken?.trim()?.takeIf { it.isNotEmpty() },
                            expiresInSec = reply.expiresIn?.takeIf { it > 0 },
                            tokenType = reply.tokenType,
                        )
                    }
                }
                else -> DeviceFlowPollResult.Failed(
                    reply.errorDescription?.takeIf { it.isNotBlank() } ?: "GitHub refused sign-in (${reply.error}).",
                )
            }
        }
    }
}
