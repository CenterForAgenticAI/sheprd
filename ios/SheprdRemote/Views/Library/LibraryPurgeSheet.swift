import SheprdRemoteCore
import SwiftUI

/// Frees space on the paired computers: removes their copies of files sent
/// before a time the person picks. Each computer first says what that would
/// free; one that cannot be reached keeps its files, and the sheet says so.
struct LibraryPurgeSheet: View {
    private enum Step: Equatable, Sendable {
        case measuring
        case measured(LibraryPurged)
        case purging
        case purged(LibraryPurged)
        case offline
        case outdated
        case failed(String)
    }

    /// What the sizes depend on; a change in it asks again.
    private struct Ask: Equatable {
        var age: LibraryPurgeAge
        var online: [String]
    }

    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    /// Runs once files are gone, for the list to read again.
    let done: () -> Void
    @State private var age = LibraryPurgeAge.quarter
    /// The time the computers were asked about, which the purge keeps to.
    @State private var before: Int64 = 0
    @State private var steps: [String: Step] = [:]
    @State private var confirming = false

    init(done: @escaping () -> Void) {
        self.done = done
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Files Older Than") {
                    ForEach(LibraryPurgeAge.allCases) { choice in
                        Button { age = choice } label: {
                            HStack {
                                Text(choice.title).foregroundStyle(.primary)
                                Spacer()
                                if choice == age { Image(systemName: "checkmark").foregroundStyle(.tint).fontWeight(.semibold) }
                            }
                            .contentShape(.rect)
                        }
                        .buttonStyle(.plain)
                        .disabled(purging)
                        .accessibilityAddTraits(choice == age ? .isSelected : [])
                    }
                }
                Section {
                    ForEach(model.shownComputers) { computer in
                        LabeledContent(model.displayName(computer)) { status(steps[computer.device]) }
                    }
                } header: {
                    Text("On Your Computers")
                } footer: {
                    Text("Everything stays listed in the Library with its name and preview. Only the copies Sheprd kept are removed, not the files in your projects.")
                }
                Section {
                    Button(role: .destructive) { confirming = true } label: {
                        Text(purging ? "Purging…" : "Purge Files").frame(maxWidth: .infinity)
                    }
                    .disabled(total.files == 0 || measuring || purging)
                }
            }
            .navigationTitle("Purge Old Files")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }.disabled(purging)
                }
            }
            .alert("Purge \(size(total))?", isPresented: $confirming) {
                Button("Purge Files", role: .destructive) { purge() }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text(consequence)
            }
        }
        .interactiveDismissDisabled(purging)
        .presentationDetents([.large])
        .task(id: Ask(age: age, online: LibraryFeed.Computers(model.fleet).online)) { await measure() }
    }

    // MARK: What it says

    @ViewBuilder
    private func status(_ step: Step?) -> some View {
        switch step {
        case nil, .measuring?:
            working(String(localized: "Checking…"))
        case let .measured(purged)?:
            Text(purged.files == 0 ? String(localized: "Nothing to purge") : size(purged)).monospacedDigit()
        case .purging?:
            working(String(localized: "Purging…"))
        case let .purged(purged)?:
            Label(String(localized: "Freed \(size(purged))"), systemImage: "checkmark.circle.fill")
                .foregroundStyle(Tokens.StatusInk.idle)
        case .offline?:
            Text("Not connected, keeps its files")
        case .outdated?:
            Text("Needs a newer Sheprd")
        case let .failed(problem)?:
            Text(problem).foregroundStyle(Tokens.StatusInk.blocked)
        }
    }

    private func working(_ text: String) -> some View {
        HStack(spacing: Tokens.Space.s) {
            ProgressView().controlSize(.small)
            Text(text)
        }
    }

    private func size(_ purged: LibraryPurged) -> String {
        let bytes = purged.bytes.formatted(.byteCount(style: .file))
        return purged.files == 1 ? String(localized: "1 file, \(bytes)") : String(localized: "\(purged.files) files, \(bytes)")
    }

    private var consequence: String {
        let from = names { if case let .measured(purged) = $0 { purged.files > 0 } else { false } }
        let away = names { step in
            switch step {
            case .offline, .failed, .outdated: true
            case .measuring, .measured, .purging, .purged: false
            }
        }
        let act = String(localized: "The copies on \(from.formatted(.list(type: .and))) sent more than \(age.title) ago are removed. This cannot be undone.")
        guard !away.isEmpty else { return act }
        let kept = away.count == 1
            ? String(localized: "\(away[0]) can’t be asked now and keeps its files.")
            : String(localized: "\(away.formatted(.list(type: .and))) can’t be asked now and keep their files.")
        return act + " " + kept
    }

    private func names(_ matches: (Step) -> Bool) -> [String] {
        model.shownComputers.filter { steps[$0.device].map(matches) ?? false }.map { model.displayName($0) }
    }

    // MARK: What it does

    private var measuring: Bool { steps.isEmpty || steps.values.contains(.measuring) }
    private var purging: Bool { steps.values.contains(.purging) }

    /// What a purge would remove from the computers that answered.
    private var total: LibraryPurged {
        steps.values.reduce(into: LibraryPurged()) { sum, step in
            guard case let .measured(purged) = step else { return }
            sum.files += purged.files
            sum.bytes += purged.bytes
        }
    }

    private func measure() async {
        guard !purging else { return }
        before = age.before(.now)
        let computers = LibraryFeed.Computers(model.fleet)
        steps = [:]
        for device in computers.all { steps[device] = computers.online.contains(device) ? Step.measuring : Step.offline }
        await ask(computers.online, dryRun: true)
    }

    private func purge() {
        let devices = steps.compactMap { device, step -> String? in
            if case let .measured(purged) = step, purged.files > 0 { device } else { nil }
        }
        for device in devices { steps[device] = .purging }
        Task {
            await ask(devices, dryRun: false)
            done()
        }
    }

    private func ask(_ devices: [String], dryRun: Bool) async {
        let fleet = model.fleet
        let time = before
        await withTaskGroup(of: (String, Step?).self) { group in
            for device in devices {
                group.addTask { (device, await Self.ask(device, before: time, dryRun: dryRun, fleet: fleet)) }
            }
            for await (device, step) in group {
                // Another age was picked meanwhile.
                guard time == before, let step else { continue }
                steps[device] = step
            }
        }
    }

    private static func ask(_ device: String, before time: Int64, dryRun: Bool, fleet: Fleet) async -> Step? {
        do {
            let purged = try await fleet.purgeLibrary(device, before: time, dryRun: dryRun)
            return dryRun ? .measured(purged) : .purged(purged)
        } catch RemoteError.status(404, _) {
            return .outdated
        } catch {
            return LibraryFeed.isCancelled(error) ? nil : Step.failed(error.localizedDescription)
        }
    }
}
