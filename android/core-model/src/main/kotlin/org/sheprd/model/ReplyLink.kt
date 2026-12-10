package org.sheprd.model

/** Which links tapped in a chat reply the app opens; anything else does nothing. */
object ReplyLink {
    /**
     * Whether [url] is a web link the browser opens: its scheme, the text before the first `:`
     * as Android's `Uri.parse` reads it, is `http` or `https`.
     */
    fun isWeb(url: String): Boolean {
        val colon = url.indexOf(':')
        if (colon < 0) return false
        val scheme = url.substring(0, colon).lowercase()
        return scheme == "http" || scheme == "https"
    }

    /** Whether a tap on [url] opens something: a web link, or a file shared from the computer ([SharedFileLink]). */
    fun opens(url: String): Boolean = isWeb(url) || SharedFileLink.parse(url) != null
}
