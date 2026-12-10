import Foundation

/// An item of the merged Library, and where the phone can ask for it.
public struct LibraryEntry: Hashable, Identifiable, Sendable {
    public var item: LibrarySentItem
    /// The paired computers, by device id, that listed it.
    public var sources: [String]
    /// The paired computer it was sent on, which said so itself.
    public var owner: String?
    /// The one it was likely sent on, when none said so.
    public var likelyOwner: String?
    /// The paired computers that said they are others.
    public var others: Set<String>

    public var id: String { item.id }

    public init(item: LibrarySentItem, sources: [String], owner: String? = nil, likelyOwner: String? = nil, others: Set<String> = []) {
        self.item = item
        self.sources = sources
        self.owner = owner
        self.likelyOwner = likelyOwner
        self.others = others
    }
}

/// Every paired computer's pages as one list. Computers read each other's
/// libraries, so the same item comes from several: it shows once, and so
/// does a link sent in several chats. Each computer is paged on its own,
/// and nothing older than where a computer's pages stop shows while it has
/// more: its next page could belong above.
public struct LibraryMerge: Equatable, Sendable {
    private struct Source: Equatable, Sendable {
        var items: [LibrarySentItem]
        var end: LibraryPlace?
        var more: Bool
        /// Whether the next page can be asked for now.
        var pages: Bool
        var counts: LibraryCounts
        var hosts: [LibraryHost]
        var repositories: [String]
        var here: LibraryHost?
    }

    private var sources: [String: Source] = [:]

    public init() {}

    public func has(_ device: String) -> Bool { sources[device] != nil }

    /// `device`'s newest page. `live` says the computer just answered it; a
    /// page kept on the phone cannot be followed by another. Older pages
    /// read before stay when the new one reaches them.
    public mutating func show(_ listing: LibraryListing, from device: String, live: Bool) {
        var source = Source(
            items: listing.items, end: listing.end, more: listing.more, pages: live,
            counts: listing.counts, hosts: listing.hosts, repositories: listing.repositories,
            here: listing.here ?? sources[device]?.here
        )
        if listing.more, let end = listing.end, let known = sources[device],
           known.items.contains(where: { !end.isBefore($0.place) }) {
            let older = known.items.filter { end.isBefore($0.place) }
            if !older.isEmpty {
                source.items += older
                source.end = known.end
                source.more = known.more
            }
        }
        sources[device] = source
    }

    /// The page of `device` after `place`, where its pages stop. Answers
    /// whether it was taken: they may have started over since it was asked
    /// for, and a page further down would leave a gap.
    @discardableResult
    public mutating func append(_ listing: LibraryListing, from device: String, after place: LibraryPlace) -> Bool {
        guard var source = sources[device], source.end == place else { return false }
        source.items += listing.items
        // A page that does not move on would be asked for forever.
        source.more = listing.more && listing.end != nil && listing.end != source.end
        source.end = listing.end ?? source.end
        source.counts = listing.counts
        source.here = listing.here ?? source.here
        sources[device] = source
        return true
    }

    /// `device` cannot be asked for more: what it sent stays, and no longer
    /// holds back what the others have.
    public mutating func pause(_ device: String) {
        sources[device]?.pages = false
    }

    public mutating func drop(_ device: String) {
        sources[device] = nil
    }

    public mutating func keep(only devices: Set<String>) {
        sources = sources.filter { devices.contains($0.key) }
    }

    /// The computer to page next, and after which item: the one whose pages
    /// stop soonest, which is what holds back the rest.
    public var next: (device: String, after: LibraryPlace)? {
        var next: (device: String, after: LibraryPlace)?
        for (device, source) in sources.sorted(by: { $0.key < $1.key }) where source.more && source.pages {
            guard let end = source.end else { continue }
            if next.map({ end.isBefore($0.after) }) ?? true { next = (device, end) }
        }
        return next
    }

    /// Everything that can show, newest first.
    public var entries: [LibraryEntry] {
        let bound = next?.after
        let owners = owners
        let likelyOwners = likelyOwners
        let identified = sources.compactMapValues { $0.here?.id }
        var found: [String: LibraryEntry] = [:]
        for (device, source) in sources.sorted(by: { $0.key < $1.key }) {
            for item in source.items {
                if let bound, bound.isBefore(item.place) { continue }
                guard var entry = found[item.id] else {
                    let host = item.host.id
                    found[item.id] = LibraryEntry(
                        item: item, sources: [device], owner: owners[host], likelyOwner: likelyOwners[host],
                        others: Set(identified.filter { $0.value != host }.keys)
                    )
                    continue
                }
                if !entry.sources.contains(device) { entry.sources.append(device) }
                // A change, such as a purge or sending it again, reaches the
                // computers that read it later: the newest copy tells.
                let older = item.version > entry.item.version ? entry.item : item
                if item.version > entry.item.version { entry.item = item }
                entry.item.hasThumb = entry.item.hasThumb || older.hasThumb
                entry.item.shared = max(entry.item.shared, older.shared)
                found[item.id] = entry
            }
        }
        var addresses = Set<String>()
        return found.values.sorted { $0.item.place.isBefore($1.item.place) }.filter { entry in
            guard entry.item.kind == .link, let url = entry.item.url else { return true }
            return addresses.insert(url).inserted
        }
    }

    /// How many items of each kind there are. Computers that read each
    /// other count the same items, so this is the most any one counts, and
    /// nil when they know different computers, as no count is then right.
    public var counts: LibraryCounts? {
        let answered = sources.values.filter { !$0.hosts.isEmpty }
        guard let first = answered.first else { return nil }
        let known = Set(first.hosts.map(\.id))
        guard answered.allSatisfy({ Set($0.hosts.map(\.id)) == known }) else { return nil }
        return answered.dropFirst().reduce(first.counts) { $0.larger($1.counts) }
    }

    /// The computers there are items from, each once, by name.
    public var hosts: [LibraryHost] {
        var seen = Set<String>()
        return sources.sorted { $0.key < $1.key }.flatMap(\.value.hosts)
            .filter { seen.insert($0.id).inserted }
            .sorted { ($0.label.lowercased(), $0.id) < ($1.label.lowercased(), $1.id) }
    }

    public var repositories: [String] {
        Set(sources.values.flatMap(\.repositories)).sorted { ($0.lowercased(), $0) < ($1.lowercased(), $1) }
    }

    /// The computer that is each host, by its own word.
    private var owners: [String: String] {
        var owners: [String: String] = [:]
        for (device, source) in sources.sorted(by: { $0.key < $1.key }) {
            if let host = source.here?.id, owners[host] == nil { owners[host] = device }
        }
        return owners
    }

    /// A computer that does not say which host it is, and knows one alone,
    /// is likely that one, unless another says the same.
    private var likelyOwners: [String: String] {
        var owners: [String: String] = [:]
        var shared = Set<String>()
        for (device, source) in sources {
            guard source.here == nil, source.hosts.count == 1, let host = source.hosts.first?.id else { continue }
            if owners.updateValue(device, forKey: host) != nil { shared.insert(host) }
        }
        return owners.filter { !shared.contains($0.key) }
    }
}

/// Which paired computer an item was sent on.
public enum LibraryOwner {
    /// The paired computer `entry` was sent on: the one that said it is that
    /// host, whatever either is called now. Only when none did, the one of
    /// its name, or the one a listing hints at, never one that said it is
    /// another.
    public static func device(of entry: LibraryEntry, among computers: [(device: String, name: String)]) -> String? {
        if let owner = entry.owner { return owner }
        let unsure = computers.filter { !entry.others.contains($0.device) }
        return device(of: entry.item.host, among: unsure) ?? entry.likelyOwner
    }

    /// The paired computer named as `host` is, when just one is. The Library
    /// names a host by its hostname and pairing by its computer name, which
    /// differ in case, punctuation, and a trailing `.local`.
    public static func device(of host: LibraryHost, among computers: [(device: String, name: String)]) -> String? {
        let wanted = plain(host.label)
        guard !wanted.isEmpty else { return nil }
        let named = computers.filter { plain($0.name) == wanted }
        return named.count == 1 ? named[0].device : nil
    }

    private static func plain(_ name: String) -> String {
        var name = name.lowercased()
        if name.hasSuffix(".local") { name.removeLast(6) }
        return String(name.filter { $0.isLetter || $0.isNumber })
    }
}

/// The items sent on one day.
public struct LibraryDay: Equatable, Identifiable, Sendable {
    /// The day's first moment.
    public let date: Date
    public var entries: [LibraryEntry]

    public var id: Date { date }

    /// `entries`, newest first, by day.
    public static func group(_ entries: [LibraryEntry], calendar: Calendar = .current) -> [LibraryDay] {
        var days: [LibraryDay] = []
        for entry in entries {
            let date = calendar.startOfDay(for: entry.item.date)
            if days.last?.date == date {
                days[days.count - 1].entries.append(entry)
            } else {
                days.append(LibraryDay(date: date, entries: [entry]))
            }
        }
        return days
    }

    /// `Today`, `Yesterday`, else `Monday 7 December` as the locale writes
    /// it, with the year once it is not this one.
    public func title(now: Date = .now, calendar: Calendar = .current, locale: Locale = .current) -> String {
        if calendar.isDate(date, inSameDayAs: now) { return "Today" }
        if let before = calendar.date(byAdding: .day, value: -1, to: now), calendar.isDate(date, inSameDayAs: before) {
            return "Yesterday"
        }
        let style = Date.FormatStyle(locale: locale, calendar: calendar, timeZone: calendar.timeZone)
            .weekday(.wide).day().month(.wide)
        let thisYear = calendar.isDate(date, equalTo: now, toGranularity: .year)
        return date.formatted(thisYear ? style : style.year())
    }
}
