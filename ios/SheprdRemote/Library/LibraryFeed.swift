import Foundation
import SheprdRemoteCore

/// One Library list: what every computer answered to a query, merged, and
/// how each of them stands. It shows the pages kept on the phone at once,
/// then what the computers answer.
@MainActor
@Observable
final class LibraryFeed {
    enum Reach: Equatable {
        case reading
        case answered
        case offline
        /// Its Sheprd has no Library yet (it answers 404).
        case outdated
        case failed(String)
    }

    /// The computers to ask, as far as that decides what is read: a list
    /// reads again when they change.
    struct Computers: Equatable {
        var all: [String]
        var online: [String]
        var connecting: [String]

        @MainActor
        init(_ fleet: Fleet) {
            let connections = fleet.signals.connections
            all = connections.map(\.id)
            online = connections.filter(\.isOnline).map(\.id)
            connecting = connections.filter { !$0.isOnline && $0.presentedStatus == .connecting }.map(\.id)
        }
    }

    private(set) var query = LibraryQuery()
    private(set) var entries: [LibraryEntry] = []
    private(set) var counts: LibraryCounts?
    /// What there is to filter by, kept while another query is read.
    private(set) var hosts: [LibraryHost] = []
    private(set) var repositories: [String] = []
    /// By device id.
    private(set) var reach: [String: Reach] = [:]
    /// Names the next page, for the list's tail to ask for once shown.
    private(set) var nextPage: String?

    @ObservationIgnored private var merge = LibraryMerge()
    @ObservationIgnored private var started = false
    /// Counts loads, so an answer to an earlier one changes nothing.
    @ObservationIgnored private var run = 0

    var reading: Bool { reach.values.contains(.reading) }

    /// No computer has a Library to show.
    var outdated: Bool { !reach.isEmpty && reach.values.allSatisfy { $0 == .outdated } }

    var answered: Bool { reach.values.contains(.answered) }

    /// Whether what it shows answers `query`, whatever words are typed.
    func shows(_ query: LibraryQuery) -> Bool {
        var mine = self.query
        mine.words = query.words
        return started && mine == query
    }

    /// Reads `next` from every computer. `restart` forgets what was read,
    /// as after a purge.
    func load(_ next: LibraryQuery, fleet: Fleet, restart: Bool = false) async {
        self.run += 1
        let run = self.run
        if restart || !started || next != query {
            started = true
            query = next
            merge = LibraryMerge()
        }
        let computers = Computers(fleet)
        merge.keep(only: Set(computers.all))
        reach = [:]
        for device in computers.all {
            let online = computers.online.contains(device)
            if !online { merge.pause(device) }
            reach[device] = online || computers.connecting.contains(device) ? Reach.reading : Reach.offline
        }
        publish()
        if next.isKept {
            let missing = computers.all.filter { !merge.has($0) && !DemoFleet.owns($0) }
            let cache = fleet.cache
            let kind = next.kind
            let kept = await Task.detached(priority: .userInitiated) {
                missing.compactMap { device in cache.library(device, kind: kind).map { (device, $0) } }
            }.value
            guard self.run == run, !Task.isCancelled else { return }
            for (device, listing) in kept where !merge.has(device) { merge.show(listing, from: device, live: false) }
            publish()
        }
        await withTaskGroup(of: Void.self) { group in
            for device in computers.online {
                group.addTask { await self.read(device, run: run, fleet: fleet) }
            }
        }
    }

    private func read(_ device: String, run: Int, fleet: Fleet) async {
        let asked = query
        do {
            let listing = try await fleet.library(device, query: asked)
            guard self.run == run else { return }
            merge.show(listing, from: device, live: true)
            reach[device] = .answered
            if asked.isKept, !DemoFleet.owns(device) { fleet.cache.save(library: listing, device: device, kind: asked.kind) }
        } catch RemoteError.status(404, _) {
            guard self.run == run else { return }
            merge.drop(device)
            reach[device] = .outdated
        } catch {
            // The screen moved on; it reads again when it comes back.
            guard self.run == run, !Self.isCancelled(error) else { return }
            merge.pause(device)
            reach[device] = .failed(error.localizedDescription)
        }
        publish()
    }

    /// Reads the page the list waits for, from the one computer whose items
    /// hold back the rest. The list's tail asks, one page at a time.
    func loadMore(fleet: Fleet) async {
        let run = self.run
        while let next = merge.next {
            do {
                let listing = try await fleet.library(next.device, query: query, after: next.after)
                guard self.run == run, !Task.isCancelled else { return }
                // Its first page may have started over meanwhile.
                guard merge.append(listing, from: next.device, after: next.after) else { continue }
            } catch {
                guard self.run == run, !Self.isCancelled(error) else { return }
                merge.pause(next.device)
                reach[next.device] = .failed(error.localizedDescription)
            }
            return publish()
        }
    }

    private func publish() {
        let entries = merge.entries
        if self.entries != entries { self.entries = entries }
        let counts = merge.counts
        if self.counts != counts { self.counts = counts }
        let hosts = merge.hosts
        if !hosts.isEmpty, self.hosts != hosts { self.hosts = hosts }
        let repositories = merge.repositories
        if !repositories.isEmpty, self.repositories != repositories { self.repositories = repositories }
        let page = merge.next.map { "\(run)/\($0.device)/\($0.after.id)" }
        if nextPage != page { nextPage = page }
    }

    static func isCancelled(_ error: any Error) -> Bool {
        Task.isCancelled || error is CancellationError || (error as? URLError)?.code == .cancelled
    }
}
