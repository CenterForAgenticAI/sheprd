import Foundation
import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

@MainActor
final class HomeRecoveryTests: XCTestCase {
    private let computer = DemoData.studio

    func testFailedReportPreservesCacheInEitherOrderUntilConfirmedEmpty() async throws {
        let home = try XCTUnwrap(DemoData.home(of: computer.device))
        var failed = home
        failed.connected = false
        failed.workspaces = []
        failed.waiting = 0
        failed.working = 0
        failed.signatures = ["pending"]
        let request = UUID()
        failed.hostRequest = request
        let account = Home.GitHubAccount(host: "github.com", login: "test")
        failed.githubHosts = [account]
        enum Arrival: CaseIterable { case beforeUnlock, duringRestore, afterRestore }
        for arrival in Arrival.allCases {
            let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
            defer { try? FileManager.default.removeItem(at: root) }
            let cache = Cache(folder: root)
            let fleet = Fleet(sessions: Sessions(), cache: cache)
            fleet.sync([computer])
            fleet.handle(.status(.online(origin: DemoData.origin)), from: computer.device)
            cache.save(home: home, device: computer.device)
            _ = cache.draft(computer.device, pane: "c2") // Flush queued writes.
            let report = LinkUpdate.event(.home(failed))
            if arrival == .beforeUnlock { fleet.handle(report, from: computer.device) }
            let restore = try XCTUnwrap(fleet.restoreMissingHomes())
            if arrival == .afterRestore { await restore.value }
            if arrival != .beforeUnlock { fleet.handle(report, from: computer.device) }
            let machine = try XCTUnwrap(fleet.machines.first)
            let row = WorkspacesListState.emptyMachineRow(for: machine, displayName: computer.name)
            XCTAssertEqual(row.title, "Workspaces unavailable")
            XCTAssertEqual(row.action, .openDetails(device: computer.device))
            XCTAssertEqual(fleet.signals.signatures[computer.device], ["pending"])
            XCTAssertEqual(fleet.signals.hostRequests.map(\.id), [request])
            XCTAssertEqual(fleet.signals.gitHubAccounts, [[account]])
            await restore.value
            await fleet.preparingChats?.value
            XCTAssertEqual(fleet.machines.first?.homeState, .unreachable)
            let restored = try XCTUnwrap(fleet.machines.first?.home)
            XCTAssertFalse(restored.connected)
            XCTAssertEqual(restored.workspaces, home.workspaces)
            XCTAssertEqual(restored.waiting, home.waiting)
            XCTAssertEqual(restored.working, home.working)
            XCTAssertEqual(restored.signatures, ["pending"])
            XCTAssertEqual(restored.hostRequest, request)
            XCTAssertEqual(restored.githubHosts, [account])
            XCTAssertTrue(fleet.signals.offlineDevices.contains(computer.device))
            XCTAssertFalse(fleet.chatItems.isEmpty)

            var resolved = failed
            resolved.signatures = nil
            resolved.githubHosts = nil
            resolved.hostRequest = nil
            fleet.handle(.event(.home(resolved)), from: computer.device)
            XCTAssertTrue(fleet.signals.signatures.isEmpty)
            XCTAssertTrue(fleet.signals.hostRequests.isEmpty)
            XCTAssertEqual(fleet.signals.gitHubAccounts, [[]])
            XCTAssertEqual(fleet.machines.first?.home?.workspaces, home.workspaces)

            _ = cache.draft(computer.device, pane: "c2")
            let relaunched = Fleet(sessions: Sessions(), cache: cache)
            relaunched.sync([computer])
            XCTAssertEqual(relaunched.machines.first?.home, home)
            var empty = resolved
            empty.connected = true
            relaunched.handle(.event(.home(empty)), from: computer.device)
            _ = cache.draft(computer.device, pane: "c2")
            XCTAssertEqual(relaunched.machines.first?.homeState, .current)
            XCTAssertTrue(relaunched.chatItems.isEmpty)
            XCTAssertEqual(cache.home(computer.device), empty)
        }
    }

    func testHostSharingNoticeAndReviewUseTheSameLiveReportDuringAnOutage() throws {
        let signals = FleetSignals()
        let online = LinkStatus.online(origin: DemoData.origin)
        var machine = Fleet.Machine(computer: computer, status: online)
        let request = UUID()
        machine.home = try XCTUnwrap(DemoData.home(of: computer.device))
        machine.home?.hostRequest = request

        func check(_ expected: Bool, line: UInt = #line) {
            signals.update(from: [machine])
            XCTAssertEqual(machine.canReviewHostSharing, expected, line: line)
            XCTAssertEqual(signals.hostRequests.map(\.id), expected ? [request] : [], line: line)
        }

        check(false) // An online link with only a cached request.
        machine.homeState = .current
        check(true)
        machine.home?.connected = false
        machine.homeState = .unreachable
        check(true)
        machine.status = .offline(reason: "Away")
        check(false)
        machine.status = online
        machine.homeState = .refused
        check(false)
    }

    func testLiveHomeWinsButGetsItsUndatedChatTimesFromDisk() async throws {
        let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let cache = Cache(folder: root)
        let fleet = Fleet(sessions: Sessions(), cache: cache)
        fleet.sync([computer])
        let home = try XCTUnwrap(DemoData.home(of: computer.device))
        var live = home
        live.workspaces[0].chats[1].summary?.lastText = "New answer"
        let date = Date(timeIntervalSince1970: 1_800_000_000)
        var saved = AnswerTimes()
        saved.update(from: home, to: live, now: date)
        cache.save(answers: saved, device: computer.device)
        _ = cache.draft(computer.device, pane: "c1")
        let restore = try XCTUnwrap(fleet.restoreMissingHomes())
        fleet.handle(.event(.home(live)), from: computer.device)
        await restore.value
        await fleet.preparingChats?.value
        XCTAssertEqual(fleet.machines.first?.home, live)
        XCTAssertEqual(fleet.chatItems.first { $0.chat.pane == "c1" }?.lastAnswer, date)
        _ = cache.draft(computer.device, pane: "c1")
    }

    func testKeychainFailureBlocksWritesAndUnlockRestoresPairingsBeforeAdding() {
        var locked = true
        var writes: [[Computer]] = []
        let model = AppModel(readPairings: {
            if locked { throw Keychain.Failure.status(-25308) }
            return [DemoData.studio]
        }, writePairings: { writes.append($0) })
        model.fleet.onSummary = nil
        XCTAssertFalse(model.pairingsLoaded)
        XCTAssertFalse(model.add(DemoData.laptop))
        XCTAssertTrue(model.computers.isEmpty)
        XCTAssertTrue(writes.isEmpty)

        locked = false
        XCTAssertTrue(model.loadPairingsIfNeeded())
        XCTAssertTrue(model.pairingsLoaded)
        XCTAssertNil(model.message)
        XCTAssertEqual(model.fleet.machines.map(\.id), [computer.device])
        XCTAssertTrue(model.storePairing(DemoData.laptop))
        XCTAssertEqual(writes.map { $0.map(\.device) }, [DemoData.computers.map(\.device)])
        XCTAssertTrue(model.loadPairingsIfNeeded())
        XCTAssertEqual(model.fleet.machines.map(\.id), DemoData.computers.map(\.device))
    }

    func testWidgetCarriesOnlyUnknownStillPairedHomesUntilLiveRefresh() throws {
        let chat = WidgetSummary.Chat(
            device: computer.device, computerId: computer.fingerprint.hex, computer: computer.name,
            pane: "c2", title: "Saved", workspace: "Forecast", workspaceId: "w1",
            needsYou: false, working: false
        )
        var forgotten = chat
        forgotten.device = DemoData.laptop.device
        forgotten.computerId = DemoData.laptop.fingerprint.hex
        var replaced = chat
        replaced.computerId = forgotten.computerId
        let previous = WidgetSummary(chats: [chat, forgotten, replaced])
        var machine = Fleet.Machine(computer: computer)
        let locked = FleetSummary(chats: [], machines: [machine]).merging(previous)
        XCTAssertEqual(locked.chats, [chat])
        machine.home = Home(computer: computer.name, fingerprint: computer.fingerprint.hex,
                            connected: false, waiting: 0, workspaces: [])
        machine.homeState = .unreachable
        XCTAssertEqual(FleetSummary(chats: [], machines: [machine]).merging(locked).chats, [chat])
        machine.status = .revoked
        XCTAssertTrue(FleetSummary(chats: [], machines: [machine]).merging(locked).chats.isEmpty)
        machine.status = .online(origin: DemoData.origin)
        machine.homeState = .current
        machine.home = try XCTUnwrap(DemoData.home(of: computer.device))
        var fresh = chat
        fresh.title = "Live"
        XCTAssertEqual(FleetSummary(chats: [fresh], machines: [machine]).merging(locked).chats, [fresh])
        machine.status = .revoked
        machine.lastKnownStatus = .revoked
        machine.homeState = .waiting
        XCTAssertTrue(FleetSummary(chats: [fresh], machines: [machine]).merging(locked).chats.isEmpty)
        machine.status = .connecting
        XCTAssertTrue(FleetSummary(chats: [fresh], machines: [machine]).merging(locked).chats.isEmpty)
        machine.status = .offline(reason: "Network unavailable")
        XCTAssertTrue(FleetSummary(chats: [fresh], machines: [machine]).merging(locked).chats.isEmpty)
        machine.status = .online(origin: DemoData.origin)
        machine.homeState = .current
        XCTAssertEqual(FleetSummary(chats: [fresh], machines: [machine]).merging(locked).chats, [fresh])
        machine.home?.workspaces = []
        XCTAssertTrue(FleetSummary(chats: [], machines: [machine]).merging(locked).chats.isEmpty)
    }

    func testFailedRetryDoesNotRestoreSharingForARevokedComputer() throws {
        let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let cache = Cache(folder: root)
        let fleet = Fleet(sessions: Sessions(), cache: cache)
        fleet.sync([computer])
        fleet.handle(.status(.revoked), from: computer.device)
        fleet.handle(.status(.connecting), from: computer.device)
        fleet.handle(.status(.offline(reason: "No network")), from: computer.device)
        XCTAssertTrue(fleet.signals.badges.isEmpty)
        _ = cache.draft(computer.device, pane: "c2")
        XCTAssertTrue(Fleet.Machine.cached(computer, in: cache).pairingRevoked)

        fleet.handle(.status(.online(origin: DemoData.origin)), from: computer.device)
        XCTAssertEqual(fleet.signals.badges.map(\.fingerprint), [computer.fingerprint])
        _ = cache.draft(computer.device, pane: "c2")
        XCTAssertFalse(Fleet.Machine.cached(computer, in: cache).pairingRevoked)
    }

    func testRefusedHomeStopsLoadingUntilRetryOrSuccess() throws {
        let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let cache = Cache(folder: root)
        let fleet = Fleet(sessions: Sessions(), cache: cache)
        fleet.sync([computer])
        fleet.handle(.status(.online(origin: DemoData.origin)), from: computer.device)
        let refusal = LinkUpdate.event(.refused(.home, message: "View limit"))
        fleet.handle(refusal, from: computer.device)
        XCTAssertEqual(HomeSummary.emptyState(for: fleet.machines), .unavailable)
        let machine = try XCTUnwrap(fleet.machines.first)
        let row = WorkspacesListState.emptyMachineRow(for: machine, displayName: computer.name)
        XCTAssertEqual(row.action, .openDetails(device: computer.device))
        XCTAssertTrue(row.subtitle.contains("declined"))
        fleet.handle(.event(.reload(.home)), from: computer.device)
        XCTAssertEqual(HomeSummary.emptyState(for: fleet.machines), .loading)
        fleet.handle(refusal, from: computer.device)
        var home = try XCTUnwrap(DemoData.home(of: computer.device))
        home.workspaces = []
        fleet.handle(.event(.home(home)), from: computer.device)
        XCTAssertEqual(HomeSummary.emptyState(for: fleet.machines), .noChats)
        XCTAssertFalse(fleet.signals.offlineDevices.contains(computer.device))
        _ = cache.draft(computer.device, pane: "c2")
    }

    func testFailureAndPairingOfferShareTheExpandedComputerSection() throws {
        let model = AppModel(readPairings: { [] })
        model.fleet.startDemo()
        let filter = model.tagFilter
        let previous = (filter.tag, filter.device, model.collapsed.computers)
        defer { (filter.tag, filter.device, model.collapsed.computers) = previous }
        filter.tag = nil
        filter.device = computer.device
        model.collapsed.computers.forget(computer.device)
        model.fleet.updateDemo {
            $0[0].homeState = .unreachable
            $0[0].home = nil
        }
        let offer = HostLink(host: "ssh:test", name: "Test", state: .offered)
        let state = WorkspacesListState.build(model: model, sort: .updated) { _ in [offer] }
        let section = try XCTUnwrap(state.sections.first { if case .machine = $0.kind { true } else { false } })
        let rows = section.rows.compactMap { state.rows[$0] }
        XCTAssertEqual(rows.count, 2)
        guard case .host = rows.first, case let .emptyMachine(failure) = rows.last else {
            return XCTFail("Expected a host offer and the connection failure")
        }
        XCTAssertEqual(failure.title, "Workspaces unavailable")
        XCTAssertEqual(failure.action, .openDetails(device: computer.device))
    }
}
