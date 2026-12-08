import SheprdRemoteCore
import XCTest
@testable import SheprdRemote

@MainActor
final class ServerDeployModelTests: XCTestCase {
    func testDeploySetsPendingStateSynchronouslyAndCancelClearsIt() {
        UserDefaults.standard.set(true, forKey: "demoServerDeploy")
        defer { UserDefaults.standard.removeObject(forKey: "demoServerDeploy") }

        let model = ServerDeployModel()
        let appModel = AppModel()

        XCTAssertNil(model.activeStep)
        XCTAssertFalse(model.isDeploying)

        model.deploy(into: appModel)

        XCTAssertEqual(model.activeStep, .creatingDroplet)
        XCTAssertTrue(model.isDeploying)
        XCTAssertNil(model.accountErrorMessage)
        XCTAssertNil(model.deployErrorMessage)

        model.cancelDeploy()

        XCTAssertNil(model.activeStep)
        XCTAssertFalse(model.isDeploying)
    }
}
