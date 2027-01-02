package org.sheprd.remote.net

import java.io.IOException
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.json.JsonElement
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import org.sheprd.model.SheprdJson

internal suspend fun Call.awaitJson(path: String): String {
    val call = this
    return suspendCancellableCoroutine { cont ->
        cont.invokeOnCancellation { call.cancel() }
        call.enqueue(
            object : Callback {
                override fun onFailure(call: Call, e: IOException) {
                    if (cont.isActive) cont.resumeWithException(e)
                }

                override fun onResponse(call: Call, response: Response) {
                    try {
                        response.use { res ->
                            val text = if (path == HostSettings.PATH) {
                                res.body?.readHostSettings().orEmpty()
                            } else {
                                res.body?.string().orEmpty()
                            }
                            if (!res.isSuccessful) {
                                if (cont.isActive) {
                                    val reason = if ("/vault/" in path) "Vault request refused" else extractRefusal(res.code, text)
                                    cont.resumeWithException(RemoteStatusException(res.code, reason))
                                }
                                return
                            }
                            if (cont.isActive) cont.resume(text)
                        }
                    } catch (e: Exception) {
                        if (cont.isActive) cont.resumeWithException(e)
                    }
                }
            },
        )
    }
}

internal fun extractRefusal(code: Int, body: String): String {
    return try {
        val el: JsonElement = SheprdJson.parseToJsonElement(body)
        val obj = el as? kotlinx.serialization.json.JsonObject
        obj?.get("error")?.let { (it as? kotlinx.serialization.json.JsonPrimitive)?.content }
            ?: obj?.get("message")?.let { (it as? kotlinx.serialization.json.JsonPrimitive)?.content }
            ?: "Computer refused request (HTTP $code)"
    } catch (_: Exception) {
        body.trim().take(200).ifEmpty { "Computer refused request (HTTP $code)" }
    }
}

/** Decide retry policy from the route alone. A context_epoch query must never allow replay. */
internal fun OkHttpClient.Builder.jsonRequest(
    url: HttpUrl, method: String, bodyJson: String?, bearer: String?,
): Request {
    val request = Request.Builder().url(url)
    if (bearer != null) request.header("Authorization", "Bearer $bearer")
    if (method == "GET" || method == "DELETE") return request.method(method, null).build()

    val path = url.encodedPath
    val oneShot = path == HostSettings.PATH || path.endsWith("/command") || "/deliveries/" in path ||
        "/auth/" in path || "/vault/" in path || path.endsWith("/changes/git") ||
        path.endsWith("/chats") || path.endsWith("/chat-moves") || path.endsWith("/automations/actions") ||
        ("/api/term/" in path && (path.endsWith("/keys") || path.endsWith("/paste")))
    val json = bodyJson ?: "{}"
    val media = "application/json".toMediaType()
    if (!oneShot) return request.method(method, json.toRequestBody(media)).build()

    // Even a retryable HTTP response must not duplicate a prompt or action.
    retryOnConnectionFailure(false).followRedirects(false)
    val bytes = json.toByteArray()
    return request.method(method, object : okhttp3.RequestBody() {
        override fun isOneShot() = true
        override fun contentType() = media
        override fun contentLength() = bytes.size.toLong()
        override fun writeTo(sink: okio.BufferedSink) { sink.write(bytes) }
    }).build()
}
