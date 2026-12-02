import Foundation
import Testing
@testable import SheprdRemoteCore

struct FleetUpdateTests {
    @Test func planSeparatesOnlineComputersFromOfflineAndOutdated() {
        let plan = FleetUpdate.plan(for: [
            .init(id: "a", name: "Studio", status: .online(origin: "https://studio.local")),
            .init(id: "b", name: "Mini", status: .online(origin: "https://mini.local")),
            .init(id: "c", name: "Laptop", status: .offline(reason: "timed out")),
            .init(id: "d", name: "Old Mac", status: .outdated),
            .init(id: "e", name: "Air", status: .connecting),
        ])
        #expect(plan.eligible.map(\.name) == ["Studio", "Mini"])
        #expect(plan.namesList == "Studio, Mini")
        #expect(plan.skipped.map(\.name) == ["Laptop", "Old Mac", "Air"])
        #expect(plan.skipped[0].reason == "offline")
        #expect(plan.skipped[1].reason == "update by hand once first")
        #expect(plan.skipped[2].reason == "connecting")
    }

    @Test func classifyHandlesRunningDisabledAndClosedApps() {
        #expect(FleetUpdate.classify(ComputerUpdate(app: nil)) == .notRunning)
        #expect(
            FleetUpdate.classify(ComputerUpdate(app: .init(stage: .disabled, detail: "local build")))
                == .disabled("local build")
        )
        #expect(
            FleetUpdate.classify(ComputerUpdate(app: .init(stage: .available, latest: "20261201.2"), asked: true))
                == .asked(latest: "20261201.2")
        )
        #expect(
            FleetUpdate.classify(ComputerUpdate(app: .init(stage: .current), asked: true))
                == .asked(latest: nil)
        )
    }

    @Test func reportSummarizesAskedAndProblems() {
        let report = FleetUpdate.Report(
            results: [
                .init(id: "a", name: "Studio", outcome: .asked(latest: "20261201.2")),
                .init(id: "b", name: "Mini", outcome: .notRunning),
                .init(id: "c", name: "Dev", outcome: .tooOld),
            ],
            skipped: [
                .init(id: "d", name: "Laptop", reason: "offline"),
            ]
        )
        #expect(report.askedCount == 1)
        #expect(report.summaryText.contains("Asked 1 computer to update."))
        #expect(report.summaryText.contains("Mini: Sheprd is not open"))
        #expect(report.summaryText.contains("Dev: update by hand once first"))
        #expect(report.summaryText.contains("Laptop: offline"))
    }
}
