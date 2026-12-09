package org.sheprd.model

/**
 * An agent's ```` ```html ```` fence: the chat shows it as a page card
 * rather than its source, and opens it in a sandbox without network.
 */
object HtmlFence {
    /** Bytes of a fence shown as a page; a longer one only shows its source. */
    const val MAX_PAGE: Int = 256 * 1024

    private const val MAX_TITLE = 80

    /** Allows the page's own inline scripts, styles, and data pictures, and nothing it would fetch. */
    const val POLICY: String = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; " +
        "img-src data: blob:; font-src data:; media-src data: blob:; form-action 'none'"

    /**
     * Removes WebRTC, which CSP does not govern and would give a page a
     * network channel, before any of the page's scripts run (as desktop's
     * `OFFLINE_SCRIPT` does).
     */
    const val OFFLINE_SCRIPT: String = "(function(){var n=['RTCPeerConnection','webkitRTCPeerConnection','mozRTCPeerConnection','RTCIceGatherer'];for(var i=0;i<n.length;i++){try{Object.defineProperty(globalThis,n[i],{value:undefined,writable:false,configurable:false});}catch(_){}}})();"

    /** Only the plain HTML5 doctype is kept first; anything odder goes after the policy. */
    private val doctype = Regex("""^\s*<!doctype\s+html\s*>""", RegexOption.IGNORE_CASE)

    fun isHtml(language: String?): Boolean = language.equals("html", ignoreCase = true)

    fun previewable(text: String): Boolean = text.toByteArray(Charsets.UTF_8).size <= MAX_PAGE

    /**
     * [html] with a Content-Security-Policy and [OFFLINE_SCRIPT] that keep it offline, placed
     * after a plain `<!doctype html>` so it stays in standards mode, and
     * first otherwise. A page's own policy can only narrow this one, as
     * browsers enforce both.
     */
    fun sandboxed(html: String): String {
        val meta = "<meta http-equiv=\"Content-Security-Policy\" content=\"$POLICY\"><script>$OFFLINE_SCRIPT</script>"
        val lead = doctype.find(html)?.range?.last?.plus(1) ?: 0
        return html.substring(0, lead) + meta + html.substring(lead)
    }

    /** The page's `<title>`, whitespace folded, for the card; null when it has none. */
    fun title(html: String): String? {
        // Plain searches, each from where the last stopped: linear on any input.
        val open = html.indexOf("<title", ignoreCase = true).takeIf { it >= 0 } ?: return null
        val start = html.indexOf('>', open).takeIf { it >= 0 }?.plus(1) ?: return null
        val end = html.indexOf("</title", start, ignoreCase = true).takeIf { it >= 0 } ?: return null
        val raw = html.substring(start, end)
        val folded = raw.split(Regex("""\s+""")).filter { it.isNotEmpty() }.joinToString(" ")
        if (folded.isEmpty()) return null
        return if (folded.length > MAX_TITLE) folded.take(MAX_TITLE - 1) + "…" else folded
    }

    /** "12 KB" or "840 B": the fence's size for the card. */
    fun sizeLabel(text: String): String {
        val bytes = text.toByteArray(Charsets.UTF_8).size
        return if (bytes < 1024) "$bytes B" else "${(bytes + 512) / 1024} KB"
    }
}
