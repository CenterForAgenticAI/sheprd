package org.sheprd.remote.net

import android.util.Log
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import org.sheprd.model.LiveInflater
import java.util.zip.DataFormatException

/**
 * Hands [listener] each binary frame of a live socket opened with
 * `?compress=deflate` as the text it inflates to, and text frames as they
 * are. A frame that cannot be inflated breaks the socket's stream, so it
 * cancels the socket, which then fails and reconnects.
 */
internal class InflatingListener(private val listener: WebSocketListener) : WebSocketListener() {
    private val inflater = LiveInflater()

    override fun onOpen(webSocket: WebSocket, response: Response) = listener.onOpen(webSocket, response)

    override fun onMessage(webSocket: WebSocket, text: String) = listener.onMessage(webSocket, text)

    override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
        val text = try {
            inflater.inflate(bytes.toByteArray())
        } catch (e: DataFormatException) {
            Log.w("SheprdLive", "Failed to inflate binary live frame (${bytes.size} bytes): ${e.message}")
            webSocket.cancel()
            return
        }
        listener.onMessage(webSocket, text)
    }

    override fun onClosing(webSocket: WebSocket, code: Int, reason: String) =
        listener.onClosing(webSocket, code, reason)

    override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
        inflater.close()
        listener.onClosed(webSocket, code, reason)
    }

    override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
        inflater.close()
        listener.onFailure(webSocket, t, response)
    }
}
