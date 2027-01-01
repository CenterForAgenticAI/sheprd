import Foundation
import SheprdRemoteCore

/// Asks the paired computers about the key they share, over their links.
struct FleetSigning: SharedSigningService {
    let fleet: Fleet

    func shared(on device: String) async throws(SharedSigningFailure) -> SharedSigning {
        try await call(device) { client, token in try await client.sharedSigning(bearer: token) }
    }

    func choose(_ mode: SigningMode, on device: String) async throws(SharedSigningFailure) -> SharedSigning {
        try await call(device) { client, token in try await client.setSigningMode(mode, bearer: token) }
    }

    func make(on device: String) async throws(SharedSigningFailure) -> SharedSigning {
        try await call(device) { client, token in try await client.makeSharedSigningKey(bearer: token) }
    }

    func remove(_ key: String, on device: String) async throws(SharedSigningFailure) -> SharedSigning {
        try await call(device) { client, token in try await client.removeSharedSigningKey(key, bearer: token) }
    }

    private func call(
        _ device: String, _ ask: @escaping @Sendable (RemoteClient, String) async throws -> SharedSigning
    ) async throws(SharedSigningFailure) -> SharedSigning {
        do {
            return try await fleet.call(device, ask)
        } catch {
            throw SharedSigningFailure(error)
        }
    }
}

extension SharedSigningFailure {
    init(_ error: any Error) {
        self = switch error {
        case is CancellationError, URLError.cancelled: .cancelled
        case FleetError.offline: .offline
        case RemoteError.status(404, _): .unsupported
        case let RemoteError.status(400 ..< 500, message): .refused(message)
        default: .unknown(error.localizedDescription)
        }
    }
}
