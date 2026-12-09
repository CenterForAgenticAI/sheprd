import Foundation

/// An agent's ```` ```html ```` fence: the chat shows it as a page card
/// rather than its source, and opens it in a sandbox without network.
public enum HTMLFence {
    /// Bytes of a fence shown as a page; a longer one only shows its source.
    public static let maxPage = 256 * 1024

    private static let maxTitle = 80

    /// Allows the page's own inline scripts, styles, and data pictures,
    /// and nothing it would fetch.
    public static let policy = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; "
        + "img-src data: blob:; font-src data:; media-src data: blob:; form-action 'none'"

    /// Removes WebRTC, which CSP does not govern and would give a page a
    /// network channel, before any of the page's scripts run (as desktop's
    /// `OFFLINE_SCRIPT` does).
    public static let offlineScript = "(function(){var n=['RTCPeerConnection','webkitRTCPeerConnection','mozRTCPeerConnection','RTCIceGatherer'];for(var i=0;i<n.length;i++){try{Object.defineProperty(globalThis,n[i],{value:undefined,writable:false,configurable:false});}catch(_){}}})();"

    public static func isHTML(_ language: String?) -> Bool {
        language?.caseInsensitiveCompare("html") == .orderedSame
    }

    public static func previewable(_ text: String) -> Bool {
        text.utf8.count <= maxPage
    }

    /// `html` with a Content-Security-Policy and `offlineScript` that keep it offline, placed
    /// after a plain `<!doctype html>` so it stays in standards mode, and
    /// first otherwise. A page's own policy can only narrow this one, as
    /// browsers enforce both.
    public static func sandboxed(_ html: String) -> String {
        let meta = "<meta http-equiv=\"Content-Security-Policy\" content=\"\(policy)\"><script>\(offlineScript)</script>"
        let lead = html.range(of: #"^\s*<!doctype\s+html\s*>"#, options: [.regularExpression, .caseInsensitive])?.upperBound
            ?? html.startIndex
        return String(html[..<lead]) + meta + String(html[lead...])
    }

    /// The page's `<title>`, whitespace folded, for the card; `nil` when it has none.
    public static func title(_ html: String) -> String? {
        // Plain searches, each from where the last stopped: linear on any input.
        guard let open = html.range(of: "<title", options: .caseInsensitive),
              let gt = html[open.upperBound...].firstIndex(of: ">"),
              let close = html.range(of: "</title", options: .caseInsensitive,
                                     range: html.index(after: gt)..<html.endIndex)
        else { return nil }
        let folded = html[html.index(after: gt)..<close.lowerBound]
            .split(whereSeparator: \.isWhitespace).joined(separator: " ")
        guard !folded.isEmpty else { return nil }
        return folded.count > maxTitle ? String(folded.prefix(maxTitle - 1)) + "…" : folded
    }

    /// "12 KB" or "840 B": the fence's size for the card.
    public static func sizeLabel(_ text: String) -> String {
        let bytes = text.utf8.count
        return bytes < 1024 ? "\(bytes) B" : "\((bytes + 512) / 1024) KB"
    }
}
