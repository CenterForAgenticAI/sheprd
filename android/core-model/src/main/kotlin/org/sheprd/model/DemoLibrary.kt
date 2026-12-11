package org.sheprd.model

/**
 * What the demo's Library holds: the demo chats' pictures, pages, files, and
 * links. Its two computers read each other, so each lists all of it.
 */
object DemoLibrary {
    private const val MINUTE = 60_000L
    private const val HOUR = 60 * MINUTE
    private const val DAY = 24 * HOUR

    private val studio = LibraryHost("demo-studio", DemoData.studio.name)
    private val laptop = LibraryHost("demo-laptop", DemoData.laptop.name)

    /** Every item of the demo, newest first. */
    fun items(nowMs: Long = System.currentTimeMillis()): List<LibraryItem> = listOf(
        media(1, nowMs - 4 * MINUTE, "Widget on the Home screen", "After a background fetch, light and dark", studio, "Weather widget", "c1"),
        LibraryItem(
            id = id(2), kind = LibraryKind.LINK, author = LibraryAuthor.AGENT, at = nowMs - 9 * MINUTE,
            title = "Reload the widget after a background fetch", url = "https://example.com/forecast/pull/412",
            host = studio, agent = "claude", chat = "Ship the widget fix", pane = "c2", repository = "forecast", shared = 3,
        ),
        LibraryItem(
            id = id(3), kind = LibraryKind.MOCKUP, author = LibraryAuthor.AGENT, at = nowMs - 26 * MINUTE,
            title = "Chart legend, three directions", name = "legend.html", mime = "text/html", size = page.length.toLong(),
            kept = true, hasThumb = false, host = studio, agent = "claude", chat = "Show the chart legend", pane = "c4", repository = "forecast",
        ),
        media(4, nowMs - 41 * MINUTE, "Legend beside the chart", "Wraps under it on a narrow phone", studio, "Show the chart legend", "c4"),
        LibraryItem(
            id = id(5), kind = LibraryKind.FILE, author = LibraryAuthor.AGENT, at = nowMs - 70 * MINUTE,
            title = "Test report", detail = "148 tests, all passing", name = "widget-tests.csv", mime = "text/csv", size = report.length.toLong(),
            kept = true, host = studio, agent = "claude", chat = "Ship the widget fix", pane = "c2", repository = "forecast",
        ),
        media(6, nowMs - DAY, "Landing page, shorter copy", "The hero and the three blurbs", laptop, "Landing page copy", "c5", agent = "codex"),
        media(7, nowMs - DAY - 20 * MINUTE, "Landing page before", null, laptop, "Landing page copy", "c5", agent = "codex", author = LibraryAuthor.USER),
        LibraryItem(
            id = id(8), kind = LibraryKind.LINK, author = LibraryAuthor.AGENT, at = nowMs - DAY - HOUR,
            title = "Writing for the web", url = "https://example.com/style/writing",
            host = laptop, agent = "codex", chat = "Landing page copy", pane = "c5", repository = "website",
        ),
        LibraryItem(
            id = id(9), kind = LibraryKind.MOCKUP, author = LibraryAuthor.AGENT, at = nowMs - 3 * DAY,
            title = "Hero options", name = "hero.html", mime = "text/html", size = page.length.toLong(),
            kept = true, host = laptop, agent = "codex", chat = "Landing page copy", pane = "c5", repository = "website",
        ),
        // Its chat is closed and its file purged, as older items are.
        media(10, nowMs - 120 * DAY, "First sketch of the forecast card", null, studio, "Forecast card ideas", "closed", kept = false),
        media(12, nowMs - 120 * DAY - HOUR, "Second sketch, with the week below", null, studio, "Forecast card ideas", "closed"),
        LibraryItem(
            id = id(11), kind = LibraryKind.LINK, author = LibraryAuthor.USER, at = nowMs - 121 * DAY,
            url = "https://example.com/weather/icons", host = studio, agent = "claude", chat = "Forecast card ideas", repository = "forecast",
        ),
    )

    /** The demo computer [device]'s answer, as `GET /api/v2/library` gives it. */
    fun listing(device: String, query: LibraryQuery, nowMs: Long = System.currentTimeMillis()): LibraryListing {
        val all = items(nowMs)
        val matching = all.filter(query.copy(kind = null)::matches)
        fun count(kind: LibraryKind) = matching.count { it.kind == kind }
        return LibraryListing(
            items = matching.filter { query.kind == null || it.kind == query.kind },
            counts = LibraryCounts(count(LibraryKind.MEDIA), count(LibraryKind.MOCKUP), count(LibraryKind.FILE), count(LibraryKind.LINK)),
            hosts = all.map { it.host }.distinct(),
            repositories = all.mapNotNull { it.repository }.distinct(),
            here = listOf(studio, laptop).firstOrNull { it.id == device },
        )
    }

    /** What a purge of the demo computer's own files would remove. */
    fun purgeable(device: String, before: Long, nowMs: Long = System.currentTimeMillis()): LibraryPurged {
        val old = items(nowMs).filter { it.host.id == device && it.at < before && it.kept }
        return LibraryPurged(old.size.toLong(), old.sumOf { it.size ?: 0L })
    }

    /** The text of a demo page or file, or null for a picture, which the app draws. */
    fun text(item: LibraryItem): String? = when (item.kind) {
        LibraryKind.MOCKUP -> page
        LibraryKind.FILE -> report
        else -> null
    }

    private fun id(number: Int): String = "00000000-0000-4000-8000-" + number.toString().padStart(12, '0')

    private fun media(
        number: Int, at: Long, title: String, detail: String?, host: LibraryHost, chat: String, pane: String,
        agent: String = "claude", author: LibraryAuthor = LibraryAuthor.AGENT, kept: Boolean = true,
    ) = LibraryItem(
        id = id(number), kind = LibraryKind.MEDIA, author = author, at = at, title = title, detail = detail,
        name = "picture-$number.png", mime = "image/png", size = 184_000L, kept = kept, hasThumb = true,
        host = host, agent = agent, chat = chat, pane = pane, repository = if (host == laptop) "website" else "forecast",
    )

    private const val report = "suite,passed,failed,seconds\nForecastTests,96,0,2.1\nForecastWidgetTests,52,0,1.7\n"

    private const val page = "<!doctype html><html><head><title>Three directions</title>" +
        "<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><style>" +
        "body{font:16px system-ui;margin:24px;color-scheme:light dark}section{border:1px solid #8886;border-radius:16px;padding:16px;margin:0 0 16px}" +
        "i{display:inline-block;width:12px;height:12px;border-radius:4px;margin-right:8px}</style></head><body><h1>Three directions</h1>" +
        "<section><h2>A. Beside</h2><p><i style=\"background:#2f7cf6\"></i>Rain <i style=\"background:#e67e22\"></i>Sun</p></section>" +
        "<section><h2>B. Below</h2><p><i style=\"background:#12a594\"></i>Wind <i style=\"background:#d6409f\"></i>UV</p></section>" +
        "<section><h2>C. On tap</h2><p>The legend opens over the chart.</p></section></body></html>"
}
