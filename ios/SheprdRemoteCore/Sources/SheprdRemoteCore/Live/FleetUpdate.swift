import Foundation

/// Planning and reporting a fleet-wide Sheprd update across paired computers
/// (`POST /api/v2/update` on each online computer).
public enum FleetUpdate {
    /// One paired computer considered for a fleet-wide update.
    public struct Target: Hashable, Sendable, Identifiable {
        public var id: String
        public var name: String
        public var status: LinkStatus

        public init(id: String, name: String, status: LinkStatus) {
            self.id = id
            self.name = name
            self.status = status
        }
    }

    public struct Skipped: Hashable, Sendable, Identifiable {
        public var id: String
        public var name: String
        public var reason: String

        public init(id: String, name: String, reason: String) {
            self.id = id
            self.name = name
            self.reason = reason
        }
    }

    /// Which paired computers can be asked right now and which are skipped.
    public struct Plan: Hashable, Sendable {
        public var eligible: [Target]
        public var skipped: [Skipped]

        public init(eligible: [Target], skipped: [Skipped]) {
            self.eligible = eligible
            self.skipped = skipped
        }

        public var namesList: String {
            eligible.map(\.name).joined(separator: ", ")
        }
    }

    /// Outcome of asking one computer to update.
    public enum Outcome: Hashable, Sendable {
        /// The computer accepted the update request (checking, downloading, or installing).
        case asked(latest: String?)
        /// Sheprd is not open on the computer, so it cannot update remotely.
        case notRunning
        /// Updates are turned off in that build.
        case disabled(String?)
        /// The computer's daemon predates the update endpoint (HTTP 404).
        case tooOld
        /// The request failed with a transport or server error.
        case failed(String)
    }

    public struct ResultEntry: Hashable, Sendable, Identifiable {
        public var id: String
        public var name: String
        public var outcome: Outcome

        public init(id: String, name: String, outcome: Outcome) {
            self.id = id
            self.name = name
            self.outcome = outcome
        }
    }

    /// Summary of a completed fleet-wide update request.
    public struct Report: Hashable, Sendable {
        public var results: [ResultEntry]
        public var skipped: [Skipped]

        public init(results: [ResultEntry], skipped: [Skipped]) {
            self.results = results
            self.skipped = skipped
        }

        public var askedCount: Int {
            results.filter { if case .asked = $0.outcome { true } else { false } }.count
        }

        public var problems: [String] {
            var lines: [String] = []
            for entry in results {
                switch entry.outcome {
                case .asked:
                    break
                case .notRunning:
                    lines.append("\(entry.name): Sheprd is not open")
                case let .disabled(detail):
                    if let detail, !detail.isEmpty {
                        lines.append("\(entry.name): \(detail)")
                    } else {
                        lines.append("\(entry.name): updates are off in that build")
                    }
                case .tooOld:
                    lines.append("\(entry.name): update by hand once first")
                case let .failed(message):
                    lines.append("\(entry.name): \(message)")
                }
            }
            for item in skipped {
                lines.append("\(item.name): \(item.reason)")
            }
            return lines
        }

        public var summaryText: String {
            let asked = askedCount
            var parts: [String] = []
            if asked > 0 {
                let noun = asked == 1 ? "1 computer" : "\(asked) computers"
                parts.append("Asked \(noun) to update. Each downloads, installs, and restarts on its own.")
            } else {
                parts.append("No computer could start an update.")
            }
            let notes = problems
            if !notes.isEmpty {
                parts.append(notes.joined(separator: " · "))
            }
            return parts.joined(separator: " ")
        }
    }

    /// Splits paired computers into online targets that can be asked now and
    /// skipped computers with a short reason.
    public static func plan(for targets: [Target]) -> Plan {
        var eligible: [Target] = []
        var skipped: [Skipped] = []
        for target in targets {
            switch target.status {
            case .online:
                eligible.append(target)
            case .connecting:
                skipped.append(Skipped(id: target.id, name: target.name, reason: "connecting"))
            case .offline:
                skipped.append(Skipped(id: target.id, name: target.name, reason: "offline"))
            case .outdated:
                skipped.append(Skipped(id: target.id, name: target.name, reason: "update by hand once first"))
            case .revoked:
                skipped.append(Skipped(id: target.id, name: target.name, reason: "unpaired"))
            case .relayBanned:
                skipped.append(Skipped(id: target.id, name: target.name, reason: "relay banned"))
            }
        }
        return Plan(eligible: eligible, skipped: skipped)
    }

    /// Maps the daemon's `POST /api/v2/update` answer into an outcome.
    public static func classify(_ update: ComputerUpdate) -> Outcome {
        guard let app = update.app else { return .notRunning }
        if app.stage == .disabled {
            return .disabled(app.detail)
        }
        return .asked(latest: app.latest)
    }
}
