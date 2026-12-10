import Foundation

/// The demo's Library: what its made-up chats sent and received. Both of
/// its computers read each other, so each lists all of it.
extension DemoData {
    private static let studioHost = LibraryHost(id: "demo-studio-host", label: "Studio")
    private static let laptopHost = LibraryHost(id: "demo-laptop-host", label: "MacBook Air")

    /// A page of `GET /api/v2/library`, as the demo computer `device` answers
    /// it: all the same but for which of them it says it is.
    public static func library(_ query: LibraryQuery, on device: String = studio.device, after place: LibraryPlace? = nil, limit: Int = 60, now: Date = .now) -> LibraryListing {
        let all = libraryItems(now: now)
        let words = query.trimmedWords.lowercased().split(separator: " ").map(String.init)
        let matching = all.filter { (item: LibrarySentItem) -> Bool in
            let text = [item.title, item.detail, item.url, item.name, item.chat].compactMap { $0 }.joined(separator: " ").lowercased()
            return (query.author == nil || item.author == query.author)
                && (query.host == nil || item.host.id == query.host)
                && (query.repository == nil || item.repository == query.repository)
                && words.allSatisfy { text.contains($0) }
        }
        let count = { (kind: LibraryKind) in matching.filter { $0.kind == kind }.count }
        let shown = matching.filter { item in
            (query.kind == nil || item.kind == query.kind) && place.map { $0.isBefore(item.place) } != false
        }
        return LibraryListing(
            items: Array(shown.prefix(limit)), more: shown.count > limit,
            counts: LibraryCounts(media: count(.media), mockup: count(.mockup), file: count(.file), link: count(.link)),
            hosts: [laptopHost, studioHost], repositories: ["forecast", "website"],
            here: device == laptop.device ? laptopHost : studioHost
        )
    }

    /// What a purge of the demo's files would remove.
    public static func libraryPurgeable(before: Int64, now: Date = .now) -> LibraryPurged {
        let old = libraryItems(now: now).filter { $0.at < before && $0.kept && $0.kind != .link }
        return LibraryPurged(files: Int64(old.count), bytes: old.reduce(0) { $0 + ($1.size ?? 0) })
    }

    /// The bytes of a demo page or file; nil for its pictures, which the app
    /// draws, and for anything else.
    public static func libraryText(_ item: LibrarySentItem) -> String? {
        switch item.kind {
        case .mockup: demoPage(title: item.label)
        case .file: "time,temperature\n09:00,11\n12:00,16\n15:00,18\n18:00,14\n"
        case .media, .link: nil
        }
    }

    private static func libraryItems(now: Date) -> [LibrarySentItem] {
        let ago = { (hours: Double) in Int64(now.addingTimeInterval(-hours * 3600).timeIntervalSince1970 * 1000) }
        let id = { (number: Int) in "00000000-0000-4000-8000-0000000000\(number)" }
        return [
            LibrarySentItem(id: id(31), kind: .media, at: ago(0.2), title: "Widget, refreshed", detail: "The new forecast after a background fetch",
                        mime: "image/jpeg", size: 284_000, hasThumb: true, host: studioHost, agent: "claude",
                        chat: "Weather widget", pane: "c1", repository: "forecast"),
            LibrarySentItem(id: id(30), kind: .link, at: ago(0.4), title: "Keeping a widget up to date",
                        url: "https://developer.apple.com/documentation/widgetkit/keeping-a-widget-up-to-date",
                        host: studioHost, agent: "claude", chat: "Weather widget", pane: "c1", repository: "forecast"),
            LibrarySentItem(id: id(29), kind: .mockup, at: ago(1.1), title: "Chart legend, 3 directions", mime: "text/html", size: 1_200,
                        host: studioHost, agent: "claude", chat: "Show the chart legend", pane: "c4", repository: "forecast"),
            LibrarySentItem(id: id(28), kind: .media, author: .user, at: ago(2), title: "The legend covers the axis", mime: "image/jpeg",
                        size: 412_000, hasThumb: true, host: studioHost, agent: "claude", chat: "Show the chart legend", pane: "c4", repository: "forecast"),
            LibrarySentItem(id: id(27), kind: .file, at: ago(3), title: "Hourly temperatures", name: "forecast.csv", mime: "text/csv", size: 58,
                        host: studioHost, agent: "claude", chat: "Ship the widget fix", pane: "c2", repository: "forecast"),
            LibrarySentItem(id: id(26), kind: .media, at: ago(25), title: "Landing page hero", detail: "Shorter copy, one button", mime: "image/jpeg",
                        size: 367_000, hasThumb: true, host: laptopHost, agent: "codex", chat: "Landing page copy", pane: "c5", repository: "website"),
            LibrarySentItem(id: id(25), kind: .link, at: ago(26), title: "Writing guidelines", url: "https://developer.apple.com/design/human-interface-guidelines/writing",
                        host: laptopHost, agent: "codex", chat: "Landing page copy", pane: "c5", repository: "website"),
            LibrarySentItem(id: id(24), kind: .mockup, at: ago(27), title: "Landing page, two layouts", mime: "text/html", size: 1_200,
                        host: laptopHost, agent: "codex", chat: "Landing page copy", pane: "c5", repository: "website"),
            LibrarySentItem(id: id(23), kind: .link, at: ago(50), title: "Swift Charts", url: "https://developer.apple.com/documentation/charts",
                        host: studioHost, agent: "claude", chat: "Chart colors", repository: "forecast"),
            LibrarySentItem(id: id(22), kind: .media, at: ago(24 * 45), title: "First sketch", mime: "image/jpeg", size: 198_000, kept: false,
                        hasThumb: true, host: studioHost, agent: "claude", chat: "Chart colors", repository: "forecast"),
            LibrarySentItem(id: id(21), kind: .file, at: ago(24 * 46), title: "Colors to compare", name: "palette.csv", mime: "text/csv", size: 58,
                        host: studioHost, agent: "claude", chat: "Chart colors", repository: "forecast"),
        ]
    }

    private static func demoPage(title: String) -> String {
        """
        <!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><title>\(title)</title>
        <style>
        :root{color-scheme:light dark}body{font:17px -apple-system,sans-serif;margin:24px}
        button{font:inherit;border:0;border-radius:14px;padding:14px 18px;margin:0 8px 12px 0;background:#2f7cf6;color:#fff}
        #card{border-radius:18px;padding:22px;background:#8882}
        </style></head><body><h2>\(title)</h2><div id="card">Tap a direction to try it.</div><p>
        <button onclick="show('A')">A</button><button onclick="show('B')">B</button><button onclick="show('C')">C</button></p>
        <script>function show(name){document.getElementById('card').textContent='Direction '+name}</script></body></html>
        """
    }
}
