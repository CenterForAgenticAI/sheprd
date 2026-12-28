import Foundation

/// A review ID is unique to one access request, including when the same
/// agent asks again. No MCP session or credentials are sent to the phone.
public struct HostSharingStatus: Decodable, Equatable, Sendable {
    public struct Session: Decodable, Equatable, Sendable, Identifiable {
        public let id: UUID
        public let label: String
        public let access: Access
        public let active: Bool

        /// What the agent may do on the Mac.
        public enum Access: String, Decodable, Sendable {
            case view, apps, control
        }

        private enum CodingKeys: CodingKey {
            case id, label, control, access, active
        }

        /// An access this app does not know is an error: its owner must not
        /// approve something else than what is shown.
        public init(from decoder: Decoder) throws {
            let values = try decoder.container(keyedBy: CodingKeys.self)
            id = try values.decode(UUID.self, forKey: .id)
            label = try values.decode(String.self, forKey: .label)
            active = try values.decode(Bool.self, forKey: .active)
            if let access = try values.decodeIfPresent(Access.self, forKey: .access) {
                self.access = access
            } else {
                access = try values.decode(Bool.self, forKey: .control) ? .control : .view
            }
        }
    }
    public let epoch: UUID?
    public let session: Session?
}

public enum HostSharingAction: Encodable, Equatable, Sendable {
    case allow(UUID), deny(UUID), stop(UUID)

    public func encode(to encoder: Encoder) throws {
        var container = encoder.singleValueContainer()
        switch self {
        case .allow(let id): try container.encode(["op": "allow", "id": id.uuidString])
        case .deny(let id): try container.encode(["op": "deny", "id": id.uuidString])
        case .stop(let epoch): try container.encode(["op": "stop", "epoch": epoch.uuidString])
        }
    }
}

/// A late refresh, decision response or frame must never restore a previous
/// screen after an action, disconnection, lock, or change of agent.
public struct HostSharingReview: Sendable {
    public private(set) var status: HostSharingStatus?
    public private(set) var pending: HostSharingAction?
    public private(set) var generation = UUID()
    public private(set) var problem: String?

    public init() {}

    public var watching: UUID? {
        guard pending == nil, status?.epoch != nil, let session = status?.session,
              session.active else { return nil }
        return session.id
    }

    public mutating func begin(_ action: HostSharingAction) -> UUID? {
        guard pending == nil, let epoch = status?.epoch else { return nil }
        switch action {
        case .allow(let id), .deny(let id):
            guard let s = status?.session, !s.active, s.id == id else { return nil }
        case .stop(let id):
            guard epoch == id else { return nil }
        }
        generation = UUID()
        pending = action
        problem = nil
        return generation
    }

    public mutating func receive(_ value: HostSharingStatus, generation expected: UUID) {
        guard generation == expected else { return }
        status = value
        pending = nil
        problem = nil
    }

    public mutating func fail(_ message: String, generation expected: UUID) {
        guard generation == expected else { return }
        self = Self()
        problem = message
    }
}
