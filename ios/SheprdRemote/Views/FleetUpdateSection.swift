import SheprdRemoteCore
import SwiftUI

/// Fleet-wide Sheprd update control for Settings > Computers and Settings >
/// Fleet: asks every online paired computer to check for and install the
/// latest signed Sheprd release in one confirmation.
struct FleetUpdateSection: View {
    @Environment(AppModel.self) private var model
    var computers: [Computer]
    @State private var confirming = false
    @State private var running = false
    @State private var report: FleetUpdate.Report?

    private var plan: FleetUpdate.Plan {
        let machinesById = Dictionary(uniqueKeysWithValues: model.fleet.machines.map { ($0.id, $0) })
        let targets = computers.map { computer in
            FleetUpdate.Target(
                id: computer.device,
                name: model.displayName(computer),
                status: machinesById[computer.device]?.status ?? .connecting
            )
        }
        return FleetUpdate.plan(for: targets)
    }

    var body: some View {
        let current = plan
        Section {
            if running {
                HStack(spacing: 8) {
                    ProgressView()
                    Text("Updating computers…").foregroundStyle(.secondary)
                }
            } else {
                Button(buttonTitle(current), systemImage: "arrow.triangle.2.circlepath") {
                    confirming = true
                }
                .disabled(current.eligible.isEmpty)
            }
        } header: {
            Text("Sheprd Updates")
        } footer: {
            Text(footerText(current))
        }
        .confirmationDialog(
            dialogTitle(current),
            isPresented: $confirming,
            titleVisibility: .visible
        ) {
            Button("Update All and Restart") { run(current) }
        } message: {
            Text(dialogMessage(current))
        }
    }

    private func buttonTitle(_ plan: FleetUpdate.Plan) -> String {
        switch plan.eligible.count {
        case 0: "Update All Computers"
        case 1: "Update 1 Online Computer"
        case let count: "Update All \(count) Online Computers"
        }
    }

    private func dialogTitle(_ plan: FleetUpdate.Plan) -> String {
        let count = plan.eligible.count
        return count == 1 ? "Update Sheprd on 1 computer?" : "Update Sheprd on \(count) computers?"
    }

    private func dialogMessage(_ plan: FleetUpdate.Plan) -> String {
        var text = "\(plan.namesList). Each computer checks for updates, installs the signed release, and restarts. Terminals and agents keep running."
        if !plan.skipped.isEmpty {
            let count = plan.skipped.count
            text += " \(count == 1 ? "1 computer is" : "\(count) computers are") currently unreachable and will be skipped."
        }
        return text
    }

    private func footerText(_ plan: FleetUpdate.Plan) -> String {
        if let report {
            return report.summaryText
        }
        if plan.eligible.isEmpty {
            return "No computers are online right now."
        }
        return "Asks every online computer to check for a newer Sheprd, install it, and restart. Terminals and agents keep running."
    }

    private func run(_ plan: FleetUpdate.Plan) {
        running = true
        report = nil
        let targets = plan.eligible
        let skipped = plan.skipped
        Task {
            let results = await withTaskGroup(of: (Int, FleetUpdate.ResultEntry).self) { group in
                for (index, target) in targets.enumerated() {
                    group.addTask { @MainActor in
                        let outcome: FleetUpdate.Outcome
                        do {
                            let update = try await model.fleet.call(target.id) { client, token in
                                try await client.askToUpdate(bearer: token)
                            }
                            outcome = FleetUpdate.classify(update)
                        } catch RemoteError.status(404, _) {
                            outcome = .tooOld
                        } catch {
                            outcome = .failed(error.localizedDescription)
                        }
                        return (index, FleetUpdate.ResultEntry(id: target.id, name: target.name, outcome: outcome))
                    }
                }
                var collected: [(Int, FleetUpdate.ResultEntry)] = []
                for await pair in group {
                    collected.append(pair)
                }
                return collected.sorted { $0.0 < $1.0 }.map(\.1)
            }
            report = FleetUpdate.Report(results: results, skipped: skipped)
            running = false
        }
    }
}
