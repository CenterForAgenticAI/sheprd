import Foundation
import SheprdRemoteCore

/// What `sheprd phone links` and `retry` ask of this app: how it reaches
/// each paired computer, so an agent can tell why one is offline without
/// the person at the phone describing its screens.
extension AgentControl {
    /// The paired computer `query` names: its device id, or the name this
    /// app shows for it.
    static func device(named query: String, model: AppModel) -> String? {
        model.computers.first { AgentLink.named(query, name: model.displayName($0), device: $0.device) }?.device
    }

    /// Every paired computer's link, or `query`'s alone; `nil` when no
    /// computer is by that name. Only the asking computer's names its
    /// addresses, device id, and log: another's says how each kind of
    /// address fared, which diagnoses it without telling the asker where
    /// that computer is.
    static func links(_ query: String?, asking: String, model: AppModel) -> [AgentLink]? {
        var computers = model.computers
        if let query {
            guard let device = device(named: query, model: model) else { return nil }
            computers = computers.filter { $0.device == device }
        }
        return AgentLink.fit(computers.map { computer in
            let link = link(computer, model: model)
            return computer.device == asking ? link : link.redacted()
        })
    }

    private static func link(_ computer: Computer, model: AppModel) -> AgentLink {
        let fleet = model.fleet
        let machine = fleet.machines.first { $0.id == computer.device }
        let status = machine?.status ?? .connecting
        let relay = fleet.relayOrigin(computer.device)
        let tried = fleet.attempts[computer.device] ?? AddressAttempts()
        var address: String?
        if case let .online(origin) = status { address = origin == relay ? "relay" : host(origin) }
        var attempts = AddressOrder.preferred(computer.origins).compactMap { origin -> AgentAttempt? in
            let kind = OriginKind(origin: origin)
            guard kind != .loopback, let host = host(origin) else { return nil }
            return AgentAttempt(address: host, kind: kind.label, attempt: tried[origin])
        }
        if let relay { attempts.append(AgentAttempt(address: "relay", kind: "Relay", attempt: tried[relay])) }
        return AgentLink(
            name: model.displayName(computer), device: computer.device, status: status, address: address,
            seen: machine?.updated, attempts: attempts, log: fleet.linkLogs[computer.device]?.lines ?? []
        )
    }

    private static func host(_ origin: String) -> String? {
        URL(string: origin)?.host(percentEncoded: false)
    }
}
