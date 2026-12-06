import Foundation
import Testing
@testable import SheprdRemoteCore

/// The computer's page shows which address the phone is trying, and why
/// each one that failed did.
struct LinkAttemptTests {
    private static func attempts(_ updates: [LinkUpdate]) -> [(String, AddressAttempt)] {
        updates.compactMap { if case let .attempt(origin, attempt) = $0 { (origin, attempt) } else { nil } }
    }

    @Test func eachAddressIsTriedThenSaysWhyItFailed() async {
        let computer = FakeComputer()
        await computer.setPing("https://other", "AA:BB")
        let link = ComputerLink(fingerprint: mac, origins: ["https://lan", "https://other"], io: await computer.io())
        await link.start()
        let seen = await collect(link) { $0.contains { if case .status(.offline) = $0 { true } else { false } } }
        var latest = AddressAttempts()
        for (origin, attempt) in Self.attempts(seen) { latest.record(attempt, for: origin) }
        #expect(Self.attempts(seen).prefix(2).map(\.1) == [.trying, .trying])
        #expect(latest["https://lan"] == .failed("Refused"))
        #expect(latest["https://other"] == .failed("Another computer answered"))
        await link.stop()
    }

    @Test func theAddressThatAnswersSaysSo() async {
        let computer = FakeComputer()
        await computer.setPing("https://tailscale", mac)
        let link = ComputerLink(fingerprint: mac, origins: ["https://lan", "https://tailscale"], io: await computer.io())
        await link.start()
        let seen = await collect(link) { $0.contains(.status(.online(origin: "https://tailscale"))) }
        #expect(seen.contains(.attempt(origin: "https://tailscale", .answered)))
        await link.stop()
    }

    @Test func goingOnlineForgetsTheAddressesStillTrying() {
        var attempts = AddressAttempts()
        attempts.record(.trying, for: "https://lan")
        attempts.record(.failed("Timed out"), for: "https://vpn")
        attempts.record(.answered, for: "https://tailscale")
        attempts.settle()
        #expect(attempts["https://lan"] == nil)
        #expect(attempts["https://vpn"] == .failed("Timed out"))
        #expect(attempts["https://tailscale"] == .answered)
    }

    @Test func networkErrorsReadInAFewWords() {
        #expect(AddressAttempt.reason(URLError(.timedOut)) == "Timed out")
        #expect(AddressAttempt.reason(URLError(.cannotConnectToHost)) == "Refused")
        #expect(AddressAttempt.reason(URLError(.cannotFindHost)) == "Name not found")
        #expect(AddressAttempt.reason(URLError(.notConnectedToInternet)) == "No network")
        #expect(AddressAttempt.reason(URLError(.serverCertificateUntrusted)) == "Certificate refused")
    }
}

/// `sheprd phone retry COMPUTER` replaces a socket that still looks open.
struct LinkRestartTests {
    @Test func aRestartLeavesAnOpenSocketAndConnectsAgain() async {
        let computer = FakeComputer()
        await computer.setPing("https://lan", mac)
        let link = ComputerLink(fingerprint: mac, origins: ["https://lan"], io: await computer.io())
        await link.start()
        await until { await computer.connects.count == 1 }
        await link.restart()
        await until { await computer.connects.count == 2 }
        #expect(await computer.connects.count == 2)
        await link.stop()
    }
}
