import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

@MainActor
final class ComputerStatusTests: XCTestCase {
    func testUnreadPairingsShowOnlyRecoveryUntilAConfirmedFirstLaunch() {
        var locked = true
        let model = AppModel(readPairings: {
            if locked { throw Keychain.Failure.status(-25308) }
            return []
        })
        model.fleet.onSummary = nil
        XCTAssertTrue(model.pairingsUnavailable)
        XCTAssertNil(HomeSummary.presentation(model: model, visible: [], hasRows: false, unreadOnly: false))
        locked = false
        model.retryPairings()
        XCTAssertFalse(model.pairingsUnavailable)
        XCTAssertFalse(model.hasComputers)
        XCTAssertNil(HomeSummary.presentation(model: model, visible: [], hasRows: false, unreadOnly: false))
    }

    func testCachedHomeCannotOverwriteANewerPushBadge() throws {
        let suite = UUID().uuidString
        let defaults = try XCTUnwrap(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let signals = FleetSignals()
        var machine = Fleet.Machine(computer: DemoData.studio, status: .online(origin: DemoData.origin))
        let fingerprint = machine.computer.fingerprint.hex
        _ = BadgeCounts.update(3, for: fingerprint, in: defaults)
        machine.home = try XCTUnwrap(DemoData.home(of: machine.id))
        machine.home?.waiting = 0
        signals.update(from: [machine])
        let cached = signals.badges
        XCTAssertEqual(signals.recordBadge(in: defaults), 3)
        machine.homeState = .unreachable
        signals.update(from: [machine])
        XCTAssertEqual(signals.recordBadge(in: defaults), 3)

        // The visible total stays zero, but this report can clear the badge.
        machine.homeState = .current
        signals.update(from: [machine])
        XCTAssertNotEqual(signals.badges, cached)
        XCTAssertEqual(signals.recordBadge(in: defaults), 0)
        XCTAssertEqual(BadgeCounts.load(from: defaults).total, 0)

        _ = BadgeCounts.update(2, for: fingerprint, in: defaults)
        machine.status = .revoked
        machine.homeState = .waiting
        signals.update(from: [machine])
        XCTAssertEqual(signals.recordBadge(in: defaults), 0)
    }

    func testConnectionDetailsDistinguishTheSocketFromTheWorkspaceList() throws {
        let online = LinkStatus.online(origin: DemoData.origin)
        var machine = Fleet.Machine(computer: DemoData.studio, lastKnownStatus: online)
        machine.home = try XCTUnwrap(DemoData.home(of: machine.id))
        XCTAssertNil(machine.workspaceDetail)

        machine.status = online
        let waiting = try XCTUnwrap(machine.workspaceDetail)
        machine.homeState = .unreachable
        let unreachable = try XCTUnwrap(machine.workspaceDetail)
        XCTAssertTrue(unreachable.contains("Herdr"))
        machine.homeState = .refused
        let refused = try XCTUnwrap(machine.workspaceDetail)
        XCTAssertEqual(Set([waiting, unreachable, refused]).count, 3)

        machine.homeState = .current
        XCTAssertNil(machine.workspaceDetail)
    }
}
