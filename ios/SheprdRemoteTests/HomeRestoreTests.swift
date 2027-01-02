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
        defer { try? FileManager.default.removeItem(at: root) }
        let cache = Cache(folder: root)
        let (gate, release) = AsyncStream<Void>.makeStream()
        defer { release.finish() }
        let fleet = Fleet(sessions: Sessions(), cache: cache) { cache, unchecked, missing in
            for await _ in gate { break }
            return await FleetCache.details(cache, unchecked, missing)
        }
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
        fleet.activate()
        let restore = try XCTUnwrap(fleet.restoringHomes)
        await restore.value
        // A slow transcript or draft scan must not delay the restored list.
        let details = try XCTUnwrap(fleet.preparingChats)
        XCTAssertEqual(fleet.chatItems.first { $0.chat.pane == "c2" }?.drafted, false)
        release.finish()
        await details.value

        let machine = try XCTUnwrap(fleet.machines.first)
        XCTAssertEqual(machine.home, home)
        XCTAssertNotNil(machine.updated)
        XCTAssertTrue(machine.stale)
        XCTAssertFalse(machine.watching)
        XCTAssertEqual(fleet.signals.waiting, home.waiting)
        XCTAssertEqual(fleet.chatItems.first { $0.chat.pane == "c2" }?.drafted, true)
        XCTAssertFalse(fleet.chatItems.isEmpty)
        XCTAssertNil(fleet.restoreMissingHomes())
    }

    func testUnlockPreservesLinkStatusLearnedWhileReading() throws {
        let home = try XCTUnwrap(DemoData.home(of: computer.device))
        let snapshot = Fleet.Machine(computer: computer, lastKnownStatus: .offline(reason: "Old"), home: home)
        var machine = Fleet.Machine(computer: computer)
        let pairing = machine.pairingID
        let online = LinkStatus.online(origin: "demo")
        machine.status = online
        machine.lastKnownStatus = online
        let beforeUnlock = machine.homeRevision
        XCTAssertTrue(machine.restore(snapshot, for: pairing))
        XCTAssertNotEqual(machine.homeRevision, beforeUnlock)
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
        let liveRevision = live.homeRevision
        XCTAssertFalse(live.restore(snapshot, for: pairing))
        XCTAssertEqual(live.homeRevision, liveRevision)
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
        machine.homeState = .current
        XCTAssertEqual(HomeSummary.emptyState(for: [machine]), .noChats)

        var other = Fleet.Machine(computer: DemoData.laptop)
        XCTAssertEqual(HomeSummary.emptyState(for: [machine, other]), .loading)
        other.status = .offline(reason: "Unreachable")
        XCTAssertEqual(HomeSummary.emptyState(for: [machine, other]), .unavailable)
        other.status = .revoked
        XCTAssertNil(HomeSummary.emptyState(for: [machine, other]))
        machine.home?.connected = false
        machine.homeState = .unreachable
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
            machines[1].homeState = .waiting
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

    func testFilteredHomeChoosesOneOverlayAfterBuildingRowsAndUnpairedCards() {
        let model = AppModel(readPairings: { [] })
        model.fleet.startDemo()
        let filter = model.tagFilter
        let scope = model.agentScopeStore
        let saved = (filter.device, filter.tag, scope.onlineOnly, scope.scope, scope.label)
        defer { (filter.device, filter.tag, scope.onlineOnly, scope.scope, scope.label) = saved }
        filter.tag = nil
        filter.device = computer.device
        scope.onlineOnly = false
        scope.scope = nil
        scope.label = nil
        let summary = HomeSummary()
        let controller = HomeListController(model: model, window: nil)
        controller.loadViewIfNeeded()
        func show(unreadOnly: Bool = false) {
            let feed = HomeListFeed(sort: .recent, summary: summary, unreadOnly: unreadOnly) {
                HomeTab.sections(model, sort: .recent, unreadOnly: unreadOnly)
            }
            controller.show(feed, titleLines: 1, detailLines: 2)
            controller.refresh()
        }
        model.fleet.updateDemo {
            $0[0].home?.workspaces[0].chats[1].unread = false
            $0[0].home?.workspaces[1].chats = []
        }
        show()
        XCTAssertNil(summary.emptyState)
        XCTAssertFalse(summary.sectionKeys.isEmpty)
        show(unreadOnly: true)
        XCTAssertEqual(summary.emptyState, .noUnread)
        scope.scope = .workspace(device: computer.device, id: "w4")
        show()
        XCTAssertEqual(summary.emptyState, .noScopeMatches)
        scope.scope = nil
        scope.onlineOnly = true
        model.fleet.updateDemo { $0[0].status = .connecting }
        show()
        XCTAssertEqual(summary.emptyState, .loading)
        model.fleet.updateDemo { $0[0].status = .offline(reason: "Away") }
        show()
        XCTAssertEqual(summary.emptyState, .onlineOnly)
        scope.onlineOnly = false
        scope.label = "Missing"
        model.fleet.updateDemo { $0[0].status = .online(origin: DemoData.origin) }
        show()
        XCTAssertEqual(summary.emptyState, .label("Missing"))
        model.fleet.updateDemo { $0[0].status = .revoked }
        show()
        XCTAssertEqual(controller.state.unpaired.map(\.device), [computer.device])
        XCTAssertNil(summary.emptyState)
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
        // The subscription is live, but the report says Herdr is down.
        machine.homeState = .current
        XCTAssertTrue(machine.watching)
        XCTAssertFalse(machine.hasCurrentHome)
        XCTAssertEqual(row().title, "Workspaces unavailable")
        XCTAssertEqual(row().subtitle, "Can’t reach Herdr")
        XCTAssertEqual(row().action, .openDetails(device: computer.device))
        XCTAssertTrue(row().accessibilityLabel.contains("Herdr"))
        XCTAssertTrue(try XCTUnwrap(machine.workspaceDetail).contains("Herdr"))
        XCTAssertEqual(HomeSummary.emptyState(for: [machine]), .unavailable)
        let failure = row()
        machine.homeState = .unreachable
        XCTAssertEqual(row(), failure)
        machine.homeState = .waiting
        XCTAssertEqual(row().title, "Connecting…")
        machine.home?.connected = true
        machine.homeState = .current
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
        machine.homeState = .current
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
        let model = AppModel(readPairings: { [] })
        model.fleet.startDemo()
        model.fleet.updateDemo {
            $0[0].home = home
            $0[1] = Fleet.Machine(computer: DemoData.laptop)
        }
        let filter = model.tagFilter
        let scope = model.agentScopeStore
        let saved = (filter.device, filter.tag, scope.onlineOnly, scope.scope)
        defer { (filter.device, filter.tag, scope.onlineOnly, scope.scope) = saved }
        filter.device = nil
        filter.tag = nil
        scope.onlineOnly = false
        scope.scope = nil
        let (sections, _) = HomeTab.sections(model, sort: .recent, unreadOnly: false)
        XCTAssertFalse(sections.isEmpty)
        XCTAssertNil(HomeSummary.presentation(
            model: model, visible: model.fleet.machines, hasRows: !sections.isEmpty, unreadOnly: false
        ))
    }
}
