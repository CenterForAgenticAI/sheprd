import Foundation

/// How this app reaches one paired computer, as an agent on a computer
/// asks with `sheprd phone links` (`control::phone::Link` there): only how
/// it connects, never what the computer shows.
public struct AgentLink: Codable, Hashable, Sendable {
    public var name: String
    public var device: String
    /// online, connecting, offline, relay_banned, revoked, or outdated.
    public var status: String
    public var reason: String?
    /// The host the live socket is open at, or `relay`.
    public var address: String?
    public var seenMs: UInt64?
    public var attempts: [AgentAttempt]
    public var log: [String]

    public init(
        name: String, device: String, status: LinkStatus, address: String? = nil, seen: Date? = nil,
        attempts: [AgentAttempt] = [], log: [String] = []
    ) {
        self.name = name
        self.device = device
        (self.status, reason) = Self.words(status)
        self.address = address
        seenMs = seen.map { UInt64(max(0, $0.timeIntervalSince1970 * 1000)) }
        self.attempts = attempts
        self.log = log
    }

    enum CodingKeys: String, CodingKey {
        case name, device, status, reason, address, attempts, log
        case seenMs = "seen_ms"
    }

    public func encode(to encoder: Encoder) throws {
        var c = encoder.container(keyedBy: CodingKeys.self)
        try c.encode(name, forKey: .name)
        if !device.isEmpty { try c.encode(device, forKey: .device) }
        try c.encode(status, forKey: .status)
        try c.encodeIfPresent(reason, forKey: .reason)
        try c.encodeIfPresent(address, forKey: .address)
        try c.encodeIfPresent(seenMs, forKey: .seenMs)
        if !attempts.isEmpty { try c.encode(attempts, forKey: .attempts) }
        if !log.isEmpty { try c.encode(log, forKey: .log) }
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        device = try c.decodeIfPresent(String.self, forKey: .device) ?? ""
        status = try c.decode(String.self, forKey: .status)
        reason = try c.decodeIfPresent(String.self, forKey: .reason)
        address = try c.decodeIfPresent(String.self, forKey: .address)
        seenMs = try c.decodeIfPresent(UInt64.self, forKey: .seenMs)
        attempts = try c.decodeIfPresent([AgentAttempt].self, forKey: .attempts) ?? []
        log = try c.decodeIfPresent([String].self, forKey: .log) ?? []
    }

    /// The status's wire name, and what it says beyond that.
    static func words(_ status: LinkStatus) -> (String, String?) {
        switch status {
        case .connecting: ("connecting", nil)
        case .online: ("online", nil)
        case let .offline(reason): ("offline", reason)
        case let .relayBanned(relay): ("relay_banned", "\(relay.host) banned this phone's network address")
        case .revoked: ("revoked", nil)
        case .outdated: ("outdated", nil)
        }
    }

    /// The link as another computer's agents may see it: no device id,
    /// address, or log (whose failures name hosts), and each try by its
    /// kind of address alone.
    public func redacted() -> AgentLink {
        var link = self
        link.device = ""
        if link.address != nil, link.address != "relay" { link.address = "direct" }
        link.attempts = attempts.map { attempt in
            var attempt = attempt
            attempt.address = ""
            attempt.reason = attempt.reason.map(Self.category)
            return attempt
        }
        link.log = []
        // A reason in free text may name a host: only fixed words leave.
        link.reason = switch status {
        case "relay_banned": "A relay banned this phone's network address"
        case "offline": reason.map(Self.offlineCategory) ?? "Connection failed"
        default: nil
        }
        return link
    }

    /// The fixed words a failure may go out as to another computer.
    static let categories: Set<String> = [
        "Timed out", "Refused", "Name not found", "No network", "Connection lost", "Certificate refused",
        AddressAttempt.anotherComputer,
    ]

    /// An offline reason as it may go out to another computer: one of the
    /// link's own fixed phrases, matched whole, else a neutral word.
    static func offlineCategory(_ reason: String) -> String {
        let fixed: Set = ["The connection closed", "The connection failed"]
        if fixed.contains(reason) || reason.wholeMatch(of: /No address answered \(\d+ tried\)/) != nil { return reason }
        return "Connection failed"
    }

    static func category(_ reason: String) -> String {
        categories.contains(reason) ? reason : "Failed"
    }

    /// Whether `query` names this computer: its device id, or its name
    /// in any case.
    public static func named(_ query: String, name: String, device: String) -> Bool {
        device == query || name.compare(query, options: [.caseInsensitive, .diacriticInsensitive]) == .orderedSame
    }

    /// The longest log line and the most lines kept.
    public static let maxLogLines = 12
    public static let maxLineLength = 160
    /// The most bytes of links, as JSON: the computer closes a socket on
    /// a message over 4 KiB, and the `driven` wrapper needs the rest.
    public static let maxBytes = 3000

    /// `links` cut to `maxBytes` encoded: logs go first, then the tries
    /// of computers online, then everyone's, then the last computers.
    public static func fit(_ links: [AgentLink], maxBytes: Int = maxBytes) -> [AgentLink] {
        var links = links.map { link in
            var link = link
            link.log = link.log.suffix(maxLogLines).map { String($0.prefix(maxLineLength)) }
            return link
        }
        let fits = { (links: [AgentLink]) in ((try? JSONEncoder().encode(links))?.count ?? .max) <= maxBytes }
        var steps: [(inout AgentLink) -> Void] = [
            { $0.log = [] },
            { if $0.status == "online" { $0.attempts = [] } },
            { $0.attempts = [] },
        ]
        while !fits(links) {
            if !steps.isEmpty {
                let step = steps.removeFirst()
                for index in links.indices { step(&links[index]) }
            } else if links.isEmpty {
                break
            } else {
                links.removeLast()
            }
        }
        return links
    }
}

/// How one address's latest try went (`control::phone::Attempt`).
public struct AgentAttempt: Codable, Hashable, Sendable {
    /// Its host, or `relay`.
    public var address: String
    public var kind: String
    /// trying, answered, or failed; `nil` before it was tried.
    public var result: String?
    public var reason: String?

    public init(address: String, kind: String, attempt: AddressAttempt?) {
        self.address = address
        self.kind = kind
        switch attempt {
        case nil: result = nil
        case .trying?: result = "trying"
        case .answered?: result = "answered"
        case let .failed(why)?:
            result = "failed"
            reason = why
        }
    }
}

/// A computer's latest link events, oldest first, for `AgentLink.log`.
public struct LinkLog: Hashable, Sendable {
    public private(set) var lines: [String] = []

    public init() {}

    public mutating func add(_ line: String, at date: Date = .now) {
        let stamp = date.formatted(.dateTime.hour(.twoDigits(amPM: .omitted)).minute(.twoDigits).second(.twoDigits))
        lines.append(String("\(stamp) \(line)".prefix(AgentLink.maxLineLength)))
        if lines.count > AgentLink.maxLogLines { lines.removeFirst(lines.count - AgentLink.maxLogLines) }
    }
}
