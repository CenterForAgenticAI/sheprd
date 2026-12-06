import Foundation

/// How one address fared in a link's latest race, so the computer's page
/// can say which address the phone is trying and why the others failed.
public enum AddressAttempt: Hashable, Sendable {
    /// Its turn in the race has come or is about to: the ping is out.
    case trying
    /// It answered as this computer.
    case answered
    /// It did not, in a few words.
    case failed(String)

    /// The failure in a few words, for a row on the computer's page; the
    /// log keeps `PathFailure.summary`, with its code and timing.
    public static func reason(_ error: Error) -> String {
        guard let code = (error as? URLError)?.code else { return error.localizedDescription }
        switch code {
        case .timedOut: return "Timed out"
        case .cannotConnectToHost: return "Refused"
        case .cannotFindHost, .dnsLookupFailed: return "Name not found"
        case .notConnectedToInternet: return "No network"
        case .networkConnectionLost: return "Connection lost"
        case .secureConnectionFailed, .serverCertificateUntrusted, .serverCertificateHasBadDate,
             .serverCertificateNotYetValid, .serverCertificateHasUnknownRoot, .clientCertificateRejected,
             .cancelled:
            // A pinned certificate that does not match cancels the call.
            return "Certificate refused"
        default: return error.localizedDescription
        }
    }

    static let anotherComputer = "Another computer answered"
}

/// Each address's latest attempt, as a link reports them.
public struct AddressAttempts: Hashable, Sendable {
    public private(set) var byOrigin: [String: AddressAttempt] = [:]

    public init() {}

    public subscript(origin: String) -> AddressAttempt? { byOrigin[origin] }

    public mutating func record(_ attempt: AddressAttempt, for origin: String) {
        byOrigin[origin] = attempt
    }

    /// Once the link is up or down, the addresses still trying were
    /// cancelled by the one that answered, so they say nothing.
    public mutating func settle() {
        byOrigin = byOrigin.filter { $0.value != .trying }
    }
}
