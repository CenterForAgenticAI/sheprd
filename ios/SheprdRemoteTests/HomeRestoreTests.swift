import Foundation
import SheprdRemoteCore
import UIKit
import XCTest
@testable import SheprdRemote

@MainActor
final class HomeRestoreTests: XCTestCase {
    private let computer = DemoData.studio

    func testForegroundRestoresProtectedHomeWithoutAConnection() async throws {
        let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        let previous = WidgetSummary.load()
        defer {
            try? FileManager.default.removeItem(at: root)
            previous.save()
        }
        let cache = Cache(folder: root)
        let fleet = Fleet(sessions: Sessions(), cache: cache)
        // Demo device ids never open a socket. Start with the pairing
        // readable and no accessible snapshot, as on a locked launch.
        fleet.sync([computer])
        XCTAssertNil(fleet.machines.first?.home)
        XCTAssertEqual(HomeSummary.emptyState(for: fleet.machines), .loading)

        let home = try XCTUnwrap(DemoData.home(of: computer.device))
        cache.save(home: home, device: computer.device)
        cache.save(draft: Cache.Draft(text: "Unsent", pictures: []), device: computer.device, pane: "c2")
        // Reading the draft waits for both queued saves.
        XCTAssertNotNil(cache.draft(computer.device, pane: "c2"))
        XCTAssertEqual(Fleet.Machine.cached(computer, in: cache).home, home)
        var published = 0
        fleet.onSummary = { published += 1 }
        fleet.activate()
        let deadline = ContinuousClock.now + .seconds(3)
        while published == 0, ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(10))
        }

        let machine = try XCTUnwrap(fleet.machines.first)
        XCTAssertEqual(machine.home, home)
        XCTAssertNotNil(machine.updated)
        XCTAssertTrue(machine.stale)
        XCTAssertFalse(machine.watching)
        XCTAssertEqual(fleet.signals.waiting, home.waiting)
        XCTAssertEqual(fleet.chatItems.first { $0.chat.pane == "c2" }?.drafted, true)
        XCTAssertNil(HomeSummary.emptyState(for: fleet.machines))
        XCTAssertNil(fleet.restoreMissingHomes())
        XCTAssertEqual(published, 1)
    }

    func testUnlockPreservesLinkStatusLearnedWhileReading() throws {
        let home = try XCTUnwrap(DemoData.home(of: computer.device))
        let snapshot = Fleet.Machine(computer: computer, lastKnownStatus: .offline(reason: "Old"), home: home)
        var machine = Fleet.Machine(computer: computer)
        let pairing = machine.pairingID
        let online = LinkStatus.online(origin: "demo")
        machine.status = online
        machine.lastKnownStatus = online
        XCTAssertTrue(machine.restore(snapshot, for: pairing))
        XCTAssertEqual(machine.home, home)
        XCTAssertEqual(machine.status, online)
        XCTAssertEqual(machine.lastKnownStatus, online)
        XCTAssertFalse(machine.hasCurrentHome)
    }

    func testLateReadKeepsLiveHomeAndIgnoresReplacedOrRevokedPairing() throws {
        let home = try XCTUnwrap(DemoData.home(of: computer.device))
        let snapshot = Fleet.Machine(computer: computer, home: home)
        var live = Fleet.Machine(computer: computer)
        let pairing = live.pairingID
        var newer = home
        newer.workspaces = []
        live.home = newer
        XCTAssertFalse(live.restore(snapshot, for: pairing))
        XCTAssertEqual(live.home, newer)

        var replacement = Fleet.Machine(computer: computer)
        XCTAssertFalse(replacement.restore(snapshot, for: pairing))
        let current = replacement.pairingID
        replacement.status = .revoked
        XCTAssertFalse(replacement.restore(snapshot, for: current))
        XCTAssertNil(replacement.home)
    }

    func testOnlyConfirmedEmptyComputersShowNoChats() throws {
        var home = try XCTUnwrap(DemoData.home(of: computer.device))
        home.workspaces = []
        var machine = Fleet.Machine(computer: computer, status: .online(origin: "demo"), home: home)
        XCTAssertNil(HomeSummary.emptyState(for: []))
        XCTAssertEqual(HomeSummary.emptyState(for: [machine]), .loading)
        machine.stale = false
        machine.watching = true
        XCTAssertEqual(HomeSummary.emptyState(for: [machine]), .noChats)

        var other = Fleet.Machine(computer: DemoData.laptop)
        XCTAssertEqual(HomeSummary.emptyState(for: [machine, other]), .loading)
        other.status = .offline(reason: "Unreachable")
        XCTAssertEqual(HomeSummary.emptyState(for: [machine, other]), .unavailable)
        other.status = .revoked
        XCTAssertNil(HomeSummary.emptyState(for: [machine, other]))
        machine.home?.connected = false
        XCTAssertEqual(HomeSummary.emptyState(for: [machine]), .unavailable)
    }

    func testHomeIgnoresHiddenComputersWhenChoosingEmptyFeedback() {
        let model = AppModel()
        model.fleet.startDemo()
        let filter = model.tagFilter
        let scope = model.agentScopeStore
        let saved = (filter.device, filter.tag, scope.onlineOnly, scope.scope)
        defer { (filter.device, filter.tag, scope.onlineOnly, scope.scope) = saved }
        filter.tag = nil
        filter.device = computer.device
        scope.onlineOnly = false
        scope.scope = nil
        model.fleet.updateDemo { machines in
            machines[0].home?.workspaces = []
            machines[1].home = nil
            machines[1].watching = false
            machines[1].status = .offline(reason: "Unreachable")
        }

        let summary = HomeSummary()
        let controller = HomeListController(model: model, window: nil)
        controller.loadViewIfNeeded()
        let feed = HomeListFeed(sort: .recent, summary: summary) {
            HomeTab.sections(model, sort: .recent, unreadOnly: false)
        }
        controller.show(feed, titleLines: 1, detailLines: 2)
        controller.refresh()
        XCTAssertEqual(summary.emptyState, .noChats)

        filter.device = nil
        controller.refresh()
        XCTAssertEqual(summary.emptyState, .unavailable)
        scope.onlineOnly = true
        controller.refresh()
        XCTAssertEqual(summary.emptyState, .noChats)

        scope.onlineOnly = false
        filter.device = computer.device
        model.fleet.updateDemo { $0[1].status = .revoked }
        controller.refresh()
        XCTAssertTrue(controller.state.unpaired.isEmpty)
        XCTAssertEqual(summary.emptyState, .noChats)
    }

    func testWorkspacesShowsHerdrFailureOnlyAfterALiveReport() throws {
        var home = try XCTUnwrap(DemoData.home(of: computer.device))
        home.workspaces = []
        home.connected = false
        var machine = Fleet.Machine(computer: computer, status: .online(origin: "demo"), home: home)
        func row() -> EmptyMachineRowData {
            WorkspacesListState.emptyMachineRow(for: machine, displayName: computer.name)
        }
        XCTAssertEqual(row().title, "Connecting…")
        machine.stale = false
        machine.watching = true
        XCTAssertEqual(row().title, "Workspaces unavailable")
        XCTAssertEqual(row().action, .openDetails(device: computer.device))
        XCTAssertTrue(row().accessibilityLabel.contains("Herdr"))
        machine.home?.connected = true
        XCTAssertEqual(row().action, .newWorkspace(device: computer.device))
    }

    func testWorkspacesWaitsForTheListEvenWhenTheLinkLooksOnline() throws {
        let online = LinkStatus.online(origin: "demo")
        var machine = Fleet.Machine(computer: computer, lastKnownStatus: online)
        func row() -> EmptyMachineRowData {
            WorkspacesListState.emptyMachineRow(for: machine, displayName: computer.name)
        }
        XCTAssertEqual(row().action, .openDetails(device: computer.device))
        machine.status = online
        XCTAssertEqual(row().action, .openDetails(device: computer.device))
        var home = try XCTUnwrap(DemoData.home(of: computer.device))
        home.workspaces = []
        machine.home = home
        machine.watching = true
        XCTAssertEqual(row().action, .newWorkspace(device: computer.device))
    }

    func testMissingComputerNeverCoversCachedTerminalAgent() throws {
        var home = try XCTUnwrap(DemoData.home(of: computer.device))
        var workspace = try XCTUnwrap(home.workspaces.first)
        workspace.chats = []
        var terminal = try XCTUnwrap(workspace.terminals.first)
        terminal.agent = try JSONDecoder().decode(
            Home.TerminalRow.DetectedAgent.self, from: Data(#"{"pane":"p3","status":"working"}"#.utf8)
        )
        workspace.terminals = [terminal]
        home.workspaces = [workspace]
        let cached = Fleet.Machine(computer: computer, home: home)
        XCTAssertNil(HomeSummary.emptyState(for: [Fleet.Machine(computer: DemoData.laptop), cached]))
    }
}
