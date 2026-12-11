import SheprdRemoteCore
import UIKit
import XCTest
@testable import SheprdRemote

@MainActor
final class ServerDeployModelTests: XCTestCase {
    func testDeploySetsPendingStateSynchronouslyAndCancelClearsIt() async {
        UserDefaults.standard.set(true, forKey: "demoServerDeploy")
        defer { UserDefaults.standard.removeObject(forKey: "demoServerDeploy") }

        let model = ServerDeployModel()
        let appModel = AppModel()
        await model.loadSavedTokenAndCatalog()

        XCTAssertNil(model.activeStep)
        XCTAssertFalse(model.isDeploying)
        XCTAssertNil(model.pendingDeploy)
        XCTAssertFalse(model.hasWorkspaceEntry)

        model.deploy(into: appModel)

        XCTAssertEqual(model.activeStep, .creatingDroplet)
        XCTAssertTrue(model.isDeploying)
        XCTAssertNotNil(model.pendingDeploy)
        XCTAssertTrue(model.hasWorkspaceEntry)
        XCTAssertNil(model.accountErrorMessage)
        XCTAssertNil(model.deployErrorMessage)

        model.cancelDeploy()

        XCTAssertNil(model.activeStep)
        XCTAssertFalse(model.isDeploying)
        XCTAssertNil(model.pendingDeploy)
        XCTAssertFalse(model.hasWorkspaceEntry)
    }

    func testDeployingServerAppearsInWorkspacesImmediatelyAndClearsOnCancel() async {
        UserDefaults.standard.set(true, forKey: "demoServerDeploy")
        defer { UserDefaults.standard.removeObject(forKey: "demoServerDeploy") }

        let appModel = AppModel()
        await appModel.serverDeploy.loadSavedTokenAndCatalog()
        appModel.serverDeploy.serverName = "sheprd-nyc3-test"
        appModel.serverDeploy.region = "nyc3"
        appModel.serverDeploy.selectedSizeSlug = "c-8"

        appModel.serverDeploy.deploy(into: appModel)

        let state = WorkspacesListState.build(model: appModel)
        guard let firstSection = state.sections.first,
              case let .deploying(header) = firstSection.kind else {
            return XCTFail("Expected a deploying VM section at the top of Workspaces")
        }
        XCTAssertEqual(header.name, "sheprd-nyc3-test")
        XCTAssertEqual(header.detail, "nyc3 · c-8")
        XCTAssertFalse(header.failed)
        XCTAssertEqual(firstSection.rows.count, 1)
        if let rowID = firstSection.rows.first, case let .deploying(row)? = state.rows[rowID] {
            XCTAssertEqual(row.title, ServerDeployStep.creatingDroplet.title)
            XCTAssertNotNil(row.progress)
            XCTAssertFalse(row.failed)
        } else {
            XCTFail("Expected deploying status row")
        }

        let summary = WorkspacesSummary()
        let controller = WorkspacesListController(model: appModel)
        controller.summary = summary
        controller.loadViewIfNeeded()
        controller.view.frame = CGRect(x: 0, y: 0, width: 393, height: 852)
        controller.viewWillAppear(false)
        controller.view.layoutIfNeeded()
        XCTAssertFalse(summary.isEmpty, "Workspaces must not show empty overlay while a VM is deploying")
        XCTAssertGreaterThanOrEqual(controller.table.numberOfSections, 1)
        XCTAssertEqual(controller.table.numberOfRows(inSection: 0), 1)

        appModel.serverDeploy.cancelDeploy()
        let afterCancel = WorkspacesListState.build(model: appModel)
        XCTAssertFalse(afterCancel.sections.contains { if case .deploying = $0.kind { true } else { false } })
    }

    func testDeployNeedsASavedAccount() {
        let model = ServerDeployModel()
        model.token = "dop_v1_typed_but_not_saved"
        XCTAssertFalse(model.canDeploy)
        model.deploy(into: AppModel())
        XCTAssertFalse(model.isDeploying, "A typed token must be saved before deploying")
    }

    func testPriceIsApproximateUntilTheCatalogLoads() async {
        let model = ServerDeployModel()
        let fast = ServerPreset.fast.fallbackSize
        XCTAssertEqual(model.price(of: fast), "~$168/mo")

        UserDefaults.standard.set(true, forKey: "demoServerDeploy")
        defer { UserDefaults.standard.removeObject(forKey: "demoServerDeploy") }
        await model.loadSavedTokenAndCatalog()
        XCTAssertEqual(model.price(of: fast), "$168/mo")
        XCTAssertEqual(model.price(of: ServerPreset.max.fallbackSize), "$1,260/mo")
    }

    func testSignInShowsAtOnceAndCancelEndsIt() async {
        UserDefaults.standard.set(true, forKey: "demoServerDeploy")
        UserDefaults.standard.set("signedOut", forKey: "demoServerDeployState")
        defer {
            UserDefaults.standard.removeObject(forKey: "demoServerDeploy")
            UserDefaults.standard.removeObject(forKey: "demoServerDeployState")
        }
        let model = ServerDeployModel()
        await model.loadSavedTokenAndCatalog()
        XCTAssertFalse(model.tokenSaved)

        await model.signInWithDigitalOcean()
        XCTAssertTrue(model.signingIn)
        XCTAssertFalse(model.canDeploy)

        model.cancelSignIn()
        XCTAssertFalse(model.signingIn)
        XCTAssertFalse(model.tokenSaved)
    }

    func testRejectedTokenShowsItsErrorAndAcceptedOneSaves() async {
        UserDefaults.standard.set(true, forKey: "demoServerDeploy")
        UserDefaults.standard.set("signedOut", forKey: "demoServerDeployState")
        defer {
            UserDefaults.standard.removeObject(forKey: "demoServerDeploy")
            UserDefaults.standard.removeObject(forKey: "demoServerDeployState")
        }
        let model = ServerDeployModel()
        model.token = "dop_v1_wrong"
        await model.saveTokenAndRefresh()
        XCTAssertFalse(model.tokenSaved)
        XCTAssertEqual(model.accountErrorMessage, DigitalOceanClient.Failure.unauthorized.localizedDescription)

        model.token = "demo"
        await model.saveTokenAndRefresh()
        XCTAssertTrue(model.tokenSaved)
        XCTAssertNil(model.accountErrorMessage)
    }

    func testDemoDestroyAndRefreshStayOffline() async throws {
        UserDefaults.standard.set(true, forKey: "demoServerDeploy")
        defer { UserDefaults.standard.removeObject(forKey: "demoServerDeploy") }
        let model = ServerDeployModel()
        await model.loadSavedTokenAndCatalog()
        let sample = try XCTUnwrap(model.catalog.droplets.first)

        await model.refreshCatalog()
        XCTAssertFalse(model.loadingCatalog)
        XCTAssertNil(model.accountErrorMessage)

        await model.destroyDroplet(sample)
        XCTAssertTrue(model.catalog.droplets.isEmpty, "The sample row goes away without asking DigitalOcean")
        XCTAssertNil(model.deployErrorMessage)
        XCTAssertTrue(model.destroyingIDs.isEmpty)
    }

    func testSizePageListsPresetsThenTiers() {
        let sizes = DropletSizing.sizes(in: "nyc3", from: ServerDeployDemo.catalog.sizes)
        let sections = ServerDeploySizePage.sections(sizes)
        // Suggested first, then each tier in the order its smallest size appears.
        XCTAssertEqual(sections.map(\.title), ["Suggested", "Basic", "General Purpose", "Memory-Optimized"])
        XCTAssertEqual(sections.first?.sizes.map(\.slug), ServerPreset.allCases.map(\.slug))
        XCTAssertTrue(ServerDeploySizePage.sections(DropletSizing.search(sizes, query: "zzz")).isEmpty)
    }

    func testNewlyDeployedCloudServerAppearsInWorkspacesEvenWithNoWorkspacesYet() throws {
        let appModel = AppModel()
        let savedTag = appModel.tagFilter.tag
        let savedDevice = appModel.tagFilter.device
        defer {
            appModel.tagFilter.tag = savedTag
            appModel.tagFilter.device = savedDevice
        }

        let relayEndpoint = try XCTUnwrap(RelayEndpoint("https://203-0-113-10.sslip.io"))
        let relay = RelayRecord(
            relays: [relayEndpoint],
            route: Data(repeating: 0x11, count: 32),
            identity: Data(repeating: 0x22, count: 32),
            dialKey: Data(repeating: 0x33, count: 32),
            tunnelKey: Data(repeating: 0x44, count: 32)
        )
        let fingerprint = try XCTUnwrap(Fingerprint((0..<32).map { String(format: "%02X", $0) }.joined(separator: ":")))
        let computer = Computer(
            device: "do-vm-test-\(UUID().uuidString.prefix(8))",
            name: "sheprd-nyc3-fresh",
            origins: [],
            fingerprint: fingerprint,
            keyKind: .software,
            keyData: Data(repeating: 0x55, count: 32),
            relay: relay
        )
        defer {
            appModel.forget(computer)
            try? appModel.removeRelay(relayEndpoint)
        }

        // Even if a tag filter was active, adding a newly deployed server must keep it visible.
        appModel.tagFilter.tag = "unrelated-tag"
        _ = appModel.addDeployedServer(computer, relayURL: "https://203-0-113-10.sslip.io")

        let state = WorkspacesListState.build(model: appModel)
        guard let section = state.sections.first(where: { section in
            if case let .machine(data) = section.kind { return data.device == computer.device }
            return false
        }), case let .machine(header) = section.kind else {
            return XCTFail("Expected newly deployed DigitalOcean VM to appear in Workspaces")
        }
        XCTAssertEqual(header.displayName, "sheprd-nyc3-fresh")
        XCTAssertTrue(header.isRemoteHost, "Cloud VMs should render with the server icon")
        XCTAssertFalse(header.collapsed)
        XCTAssertEqual(section.rows.count, 1, "VM with no workspaces yet should show a visible status/action row")
        if let rowID = section.rows.first, case let .emptyMachine(row)? = state.rows[rowID] {
            XCTAssertEqual(row.device, computer.device)
        } else {
            XCTFail("Expected empty-machine status row for newly created VM")
        }

        // Collapsing the computer must still hide its child row cleanly.
        appModel.collapsed.computers.toggle(computer.device)
        let folded = WorkspacesListState.build(model: appModel)
        let foldedSection = folded.sections.first { section in
            if case let .machine(data) = section.kind { return data.device == computer.device }
            return false
        }
        XCTAssertEqual(foldedSection?.rows.count, 0)
    }
}
