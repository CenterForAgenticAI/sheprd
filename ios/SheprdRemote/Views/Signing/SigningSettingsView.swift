import SheprdRemoteCore
import SwiftUI
import UIKit

/// Settings > Commit Signing: whether commits wait for the person, the one
/// key every computer signs with, the steps to have GitHub know it, and the
/// computers that have it.
struct SigningSettingsView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    @State private var copied = false
    @State private var removing = false
    @State private var makingAnyway = false
    @State private var removingOld = false
    @State private var oldProblem: String?

    private var store: SharedSigningStore { model.sharedSigning }
    private var thisDevice: String { UIDevice.current.model }
    private var paired: [Computer] {
        #if DEBUG
        if SharedSigningStore.demo != nil { return model.shownComputers }
        #endif
        return model.computers
    }

    private var devices: [String] { paired.map(\.device) }
    private static let gitHub = URL(string: "https://github.com/settings/ssh/new")
    private static let gitHubKeys = URL(string: "https://github.com/settings/keys")

    var body: some View {
        List {
            if let problem = store.problem {
                Section { Text(verbatim: problem).foregroundStyle(Tokens.ToneInk.attention) }
            }
            choice
            if store.disputed { conflict }
            if let key = store.key { keySection(key) } else if store.keys.isEmpty { setUp }
            if !devices.isEmpty { computers }
            if store.key != nil {
                Section {
                    Button(store.work == .removing ? "Removing…" : "Remove Key", role: .destructive) { removing = true }
                        .disabled(store.work != nil)
                }
            }
            if let old = model.signing.key { oldKey(SSHSignature.fingerprint(old)) }
        }
        .navigationTitle("Commit Signing")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: model.fleet.signals.connections) { await load() }
        .refreshable { await load() }
        .confirmationDialog("Remove the signing key?", isPresented: $removing, titleVisibility: .visible) {
            Button("Remove From All Computers", role: .destructive) { Task { await store.remove(devices) } }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Agents stop signing commits. A computer that is offline keeps its copy until this \(thisDevice) or Sheprd reaches it. Also delete the key on GitHub.")
        }
        .confirmationDialog("Some computers did not answer", isPresented: $makingAnyway, titleVisibility: .visible) {
            Button("Make Key Anyway") { make() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("\(silent) may already have a key. Making another leaves you with two to add to GitHub.")
        }
        .confirmationDialog("Delete this \(thisDevice)’s old key?", isPresented: $removingOld, titleVisibility: .visible) {
            Button("Delete Old Key", role: .destructive) { removeOld() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Commits it signed stay Verified while the key is on GitHub.")
        }
    }

    private var choice: some View {
        Section {
            pick(.atOnce, "Sign Without Me", "Commits are signed at once, even with your other devices off.")
            pick(.ask, "Confirm Every Commit", "Each commit waits in its chat until you approve it, on any of your devices.")
        } header: {
            Text("When an Agent Commits")
        } footer: {
            if store.approval == .ask {
                Text("After 10 minutes without an answer, a commit is made unsigned.")
            }
        }
    }

    private func pick(_ approval: SigningApproval, _ title: LocalizedStringKey, _ detail: LocalizedStringKey) -> some View {
        let on = store.approval == approval
        return Button {
            if !on { Feedback.shared.touch(.select) }
            Task { await store.choose(approval, devices: devices) }
        } label: {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).foregroundStyle(.primary)
                    Text(detail).font(.footnote).foregroundStyle(.secondary)
                }
                Spacer(minLength: 0)
                Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(.tint).opacity(on ? 1 : 0)
                    .accessibilityHidden(true)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
        .accessibilityIdentifier(approval == .ask ? "signing-confirm" : "signing-auto")
    }

    private var setUp: some View {
        Section {
            Button { if store.silent.isEmpty { make() } else { makingAnyway = true } } label: {
                HStack {
                    Label(store.work == .making ? "Making Key…" : "Make Key", systemImage: "signature")
                    if store.work == .making || (!devices.isEmpty && !store.settled) {
                        Spacer()
                        ProgressView()
                    }
                }
            }
            .disabled(store.work != nil || !store.settled)
        } header: {
            Text("Key")
        } footer: {
            if devices.isEmpty {
                Text("Pair a computer first. Your computers keep the key, and sign with it.")
            } else if store.settled, !store.silent.isEmpty {
                Text("\(silent) did not answer and may already have a key.")
            } else {
                Text("Sheprd makes one key and copies it to each of your computers that can protect it.")
            }
        }
    }

    /// Computers that name different keys, for the person to tell which is
    /// theirs.
    private var conflict: some View {
        Section {
            ForEach(store.keys.sorted { $0.key < $1.key }, id: \.key) { key, devices in
                let on = key == store.key
                Button { store.pick(key) } label: {
                    HStack(spacing: 12) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: names(devices)).foregroundStyle(.primary)
                            Text(verbatim: SharedSigning.fingerprint(key) ?? key)
                                .font(.caption.monospaced()).foregroundStyle(.secondary)
                        }
                        Spacer(minLength: 0)
                        Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(.tint).opacity(on ? 1 : 0)
                            .accessibilityHidden(true)
                    }
                    .contentShape(.rect)
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        } header: {
            Text("Which Key Is Yours?")
        } footer: {
            VStack(alignment: .leading, spacing: 6) {
                Text("Pick the one that Settings > Commit signing shows in Sheprd on your own computer. Add no other to GitHub.")
                if let missing = store.missing {
                    Text("The key used here before is \(SharedSigning.fingerprint(missing) ?? missing). No computer that answered has it.")
                }
            }
        }
    }

    private func keySection(_ key: String) -> some View {
        Section {
            VStack(alignment: .leading, spacing: 2) {
                Text("Fingerprint")
                Text(verbatim: SharedSigning.fingerprint(key) ?? key)
                    .font(.caption.monospaced()).foregroundStyle(.secondary).textSelection(.enabled)
            }
            Button(copied ? "Copied" : "Copy Public Key", systemImage: copied ? "checkmark" : "doc.on.doc") { copy(key) }
            Button("Copy and Open GitHub", systemImage: "arrow.up.right.square") {
                copy(key)
                if let url = Self.gitHub { openURL(url) }
            }
        } header: {
            Text("Key")
        } footer: {
            VStack(alignment: .leading, spacing: 6) {
                Text("On GitHub, choose the key type “Signing Key”. Until it is added there, commits show as Unverified.")
                if !store.silent.isEmpty {
                    Text("\(silent) did not answer and may have another key. Before you add this one, check its fingerprint in Sheprd on your own computer.")
                }
            }
        }
    }

    private var computers: some View {
        Section {
            ForEach(paired, id: \.device) { computer in
                let unasked = store.signsUnasked(computer.device)
                LabeledContent {
                    Text(verbatim: state(of: computer.device))
                } label: {
                    Text(verbatim: computer.name)
                    if unasked {
                        Text("Signs without asking until it hears your choice").foregroundStyle(Tokens.ToneInk.attention)
                    } else if store.awaitsRemoval(computer.device) {
                        Text("Removes the key once it is back")
                    }
                }
            }
        } header: {
            Text("Computers")
        } footer: {
            Text("Anything running as you on a computer with the key can sign with it. Chats started from now on use it.")
        }
    }

    private func state(of device: String) -> String {
        switch store.computers[device] {
        case nil, .asking: String(localized: "Checking…")
        case .offline: String(localized: "Offline")
        case .unsupported: String(localized: "Update Sheprd")
        case let .failed(message): message
        case let .known(shared) where shared.holds && shared.public == store.key: String(localized: "Ready")
        case let .known(shared) where shared.holds: String(localized: "Another key")
        case .known: String(localized: "No key")
        }
    }

    /// The key this device made before computers shared one: it signs only
    /// where there is no shared key.
    private func oldKey(_ fingerprint: String) -> some View {
        Section {
            if let oldProblem { Text(verbatim: oldProblem).foregroundStyle(Tokens.ToneInk.attention) }
            Text(verbatim: fingerprint).font(.caption.monospaced()).foregroundStyle(.secondary).textSelection(.enabled)
            Button("Delete Old Key", role: .destructive) { removingOld = true }
        } header: {
            Text("Old Key on This \(thisDevice)")
        } footer: {
            Text("It signs only on computers without the key above. Once those are ready, delete it here and on GitHub.")
        }
    }

    /// The computers that did not answer, by name.
    private var silent: String { names(store.silent) }

    private func names(_ devices: [String]) -> String {
        paired.filter { devices.contains($0.device) }.map(\.name).formatted(.list(type: .and))
    }

    private func load() async {
        #if DEBUG
        if SharedSigningStore.demo != nil { return store.showDemo(devices) }
        #endif
        await store.load(devices)
    }

    private func make() { Task { await store.make(devices) } }

    private func copy(_ key: String) {
        UIPasteboard.general.string = key
        store.pick(key)
        copied = true
        Feedback.shared.touch(.select)
    }

    private func removeOld() {
        oldProblem = nil
        Task {
            do {
                try await model.signing.removeKey(model.fleet, computers: devices)
                if let url = Self.gitHubKeys { openURL(url) }
            } catch {
                oldProblem = error.localizedDescription
            }
        }
    }
}
