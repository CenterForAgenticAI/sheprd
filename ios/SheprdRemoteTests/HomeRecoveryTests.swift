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
        for liveFirst in [false, true] {
            let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
            defer { try? FileManager.default.removeItem(at: root) }
            let cache = Cache(folder: root)
            let fleet = Fleet(sessions: Sessions(), cache: cache)
            fleet.sync([computer])
            cache.save(home: home, device: computer.device)
            _ = cache.draft(computer.device, pane: "c2") // Flush queued writes.
            let restore = try XCTUnwrap(fleet.restoreMissingHomes())
            if !liveFirst { await restore.value }
            fleet.handle(.event(.home(failed)), from: computer.device)
            await restore.value
            await fleet.preparingChats?.value
            XCTAssertEqual(fleet.machines.first?.homeState, .unreachable)
            XCTAssertEqual(fleet.machines.first?.home, home)
            XCTAssertTrue(fleet.signals.offlineDevices.contains(computer.device))
            XCTAssertFalse(fleet.chatItems.isEmpty)

            _ = cache.draft(computer.device, pane: "c2")
            let relaunched = Fleet(sessions: Sessions(), cache: cache)
            relaunched.sync([computer])
            XCTAssertEqual(relaunched.machines.first?.home, home)
            var empty = failed
            empty.connected = true
            relaunched.handle(.event(.home(empty)), from: computer.device)
            _ = cache.draft(computer.device, pane: "c2")
            XCTAssertEqual(relaunched.machines.first?.homeState, .current)
            XCTAssertTrue(relaunched.chatItems.isEmpty)
            XCTAssertEqual(cache.home(computer.device), empty)
        }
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
        machine.status = .revoked
        XCTAssertTrue(FleetSummary(chats: [], machines: [machine]).merging(locked).chats.isEmpty)
        machine.status = .online(origin: DemoData.origin)
        machine.homeState = .current
        machine.home = try XCTUnwrap(DemoData.home(of: computer.device))
        var fresh = chat
        fresh.title = "Live"
        XCTAssertEqual(FleetSummary(chats: [fresh], machines: [machine]).merging(locked).chats, [fresh])
        machine.home?.workspaces = []
        XCTAssertTrue(FleetSummary(chats: [], machines: [machine]).merging(locked).chats.isEmpty)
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
