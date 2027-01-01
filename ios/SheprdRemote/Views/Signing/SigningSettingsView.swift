import SheprdRemoteCore
import SwiftUI
import UIKit

/// Settings > Commit Signing: whether commits wait for the person or are
/// signed on this device, the one key every computer signs with otherwise,
/// the steps to have GitHub know it, and the computers that have it.
struct SigningSettingsView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    @State private var copied = false
    @State private var copiedOwn = false
    @State private var removing = false
    @State private var makingAnyway = false
    @State private var removingOwn = false
    @State private var ownProblem: String?
    @State private var settingUp = false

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
            waiting
            choice
            if store.approval == .phone {
                signers
            } else {
                if store.disputed { conflict }
                if let key = store.key { keySection(key) } else if store.keys.isEmpty { setUp }
            }
            if !devices.isEmpty { computers }
            if store.approval != .phone, store.key != nil {
                Section {
                    Button(store.work == .removing ? "Removing…" : "Remove Key", role: .destructive) { removing = true }
                        .disabled(store.work != nil)
                }
            }
            if let own = model.signing.key { ownKey(SSHSignature.fingerprint(own)) }
        }
        .navigationTitle("Commit Signing")
        .navigationBarTitleDisplayMode(.inline)
        .task(id: model.fleet.signals.connections) { await load() }
        .refreshable { await load() }
        .sheet(isPresented: $settingUp) { SigningSetupSheet(computers: paired).environment(model) }
        #if DEBUG
        .task { if SharedSigningStore.demo == "setup" { settingUp = true } }
        #endif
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
        .confirmationDialog("Delete this \(thisDevice)’s key?", isPresented: $removingOwn, titleVisibility: .visible) {
            Button("Delete Key", role: .destructive) { removeOwn() }
            Button("Cancel", role: .cancel) {}
        } message: {
            if store.approval == .phone {
                Text("Commits then fail unless another device signs them, until you set this one up again or pick another choice. Commits it signed stay Verified.")
            } else {
                Text("Commits it signed stay Verified.")
            }
        }
    }

    /// What waits for this device's signature, also after its sheet was
    /// swiped away.
    @ViewBuilder
    private var waiting: some View {
        if !model.signing.pending.isEmpty {
            Section("Waiting") {
                ForEach(model.signing.pending) { one in
                    Button { model.signing.open(one.id) } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: one.object.subject).foregroundStyle(.primary)
                            Text(verbatim: one.request.computer).font(.footnote).foregroundStyle(.secondary)
                        }
                    }
                    .accessibilityIdentifier("signing-waiting")
                }
            }
        }
    }

    private var choice: some View {
        Section {
            pick(.atOnce, "Sign Without Me", "Commits are signed at once, even with your other devices off.")
            pick(.ask, "Confirm Every Commit", "Each commit waits in its chat until you approve it, on any of your devices. The computer signs.")
            pick(.phone, "Sign on My Phone", "\(VaultKeys.biometryName) signs each commit here. No computer can sign without you.")
        } header: {
            Text("When an Agent Commits")
        } footer: {
            switch store.approval {
            case .atOnce: EmptyView()
            case .ask: Text("After 10 minutes without an answer, a commit is made unsigned.")
            case .phone: Text("After 10 minutes without an answer, the commit stops, and its agent tells you.")
            }
        }
    }

    private func pick(_ approval: SigningApproval, _ title: LocalizedStringKey, _ detail: LocalizedStringKey) -> some View {
        let on = store.approval == approval
        return Button {
            // Nothing changes before the last step of the sheet.
            if approval == .phone {
                if !on || model.signing.key == nil || !store.keys.isEmpty { settingUp = true }
                return
            }
            if !on { Feedback.shared.touch(.select) }
            Task { await store.choose(approval, devices: devices) }
        } label: {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 8) {
                        Text(title).foregroundStyle(.primary)
                        if approval == .phone {
                            Pill(text: String(localized: "Strongest"), color: Tokens.Tone.ready, ink: Tokens.ToneInk.ready)
                        }
                    }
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
        .accessibilityIdentifier("signing-\(approval.rawValue)")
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
                    if unasked, store.approval == .phone {
                        Text("Can sign without you until its key is removed").foregroundStyle(Tokens.ToneInk.attention)
                    } else if unasked {
                        Text("Signs without asking until it hears your choice").foregroundStyle(Tokens.ToneInk.attention)
                    } else if store.awaitsRemoval(computer.device) {
                        Text("Removes the key once it is back")
                    }
                }
            }
        } header: {
            Text("Computers")
        } footer: {
            if store.approval == .phone {
                Text("Chats started from now on ask your phone. Pair a computer with this \(thisDevice) for it to sign there.")
            } else {
                Text("Anything running as you on a computer with the key can sign with it. Chats started from now on use it.")
            }
        }
    }

    private func state(of device: String) -> String {
        switch store.computers[device] {
        case nil, .asking: String(localized: "Checking…")
        case .offline: String(localized: "Offline")
        case .unsupported: String(localized: "Update Sheprd")
        case let .failed(message): message
        case let .known(shared) where store.approval == .phone:
            if shared.public != nil {
                String(localized: "Has the key")
            } else if model.signing.enrollments[device] == .enrolled || shared.signers != nil {
                String(localized: "Asks you")
            } else {
                String(localized: "No phone signs")
            }
        case let .known(shared) where shared.holds && shared.public == store.key: String(localized: "Ready")
        case let .known(shared) where shared.holds: String(localized: "Another key")
        case .known: String(localized: "No key")
        }
    }

    /// This device and the others that sign, each with a key of its own.
    private var signers: some View {
        Section {
            if model.signing.key == nil {
                Button { settingUp = true } label: {
                    LabeledContent {
                        Text("Set Up").foregroundStyle(.tint)
                    } label: {
                        Text("This \(thisDevice)").foregroundStyle(.primary)
                        Text("Has no key yet, so it cannot sign")
                    }
                }
                .accessibilityIdentifier("signing-set-up")
            } else {
                LabeledContent {
                    Text("Ready")
                } label: {
                    Text("This \(thisDevice)")
                    Text("In its secure chip")
                }
            }
            ForEach(others, id: \.key) { signer in
                LabeledContent {
                    Text("Ready")
                } label: {
                    Text(verbatim: signer.name)
                    Text(verbatim: SharedSigning.fingerprint(signer.key) ?? signer.key)
                        .font(.caption.monospaced()).lineLimit(1).truncationMode(.middle)
                }
            }
        } header: {
            Text("Keys That Sign")
        } footer: {
            Text("Each iPhone or iPad has a key of its own to add to GitHub. Set up another one here, on that device.")
        }
    }

    private var others: [SigningDevice] {
        let mine = model.signing.key.map(SSHSignature.publicKey)
        return store.signers.keys.filter { $0.key != mine }.sorted { ($0.name, $0.key) < ($1.name, $1.key) }
    }

    /// This device's own key: it signs while the person signs on their phone,
    /// and where there is no shared key.
    private func ownKey(_ fingerprint: String) -> some View {
        Section {
            if let ownProblem { Text(verbatim: ownProblem).foregroundStyle(Tokens.ToneInk.attention) }
            Text(verbatim: fingerprint).font(.caption.monospaced()).foregroundStyle(.secondary).textSelection(.enabled)
            if let own = model.signing.key {
                let line = SSHSignature.publicKey(own) + " Sheprd (\(thisDevice))"
                Button(copiedOwn ? "Copied" : "Copy Public Key", systemImage: copiedOwn ? "checkmark" : "doc.on.doc") {
                    UIPasteboard.general.string = line
                    copiedOwn = true
                    Feedback.shared.touch(.select)
                }
            }
            Button("Delete Key", role: .destructive) { removingOwn = true }
        } header: {
            Text("Key of This \(thisDevice)")
        } footer: {
            if store.approval == .phone {
                Text("GitHub shows commits as Verified once this key is added there as a Signing Key.")
            } else {
                Text("It signs only on computers without the key above. Once those are ready, delete it here and on GitHub.")
            }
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

    private func removeOwn() {
        ownProblem = nil
        Task {
            do {
                try await model.signing.removeKey(model.fleet, computers: devices)
                if let url = Self.gitHubKeys { openURL(url) }
            } catch {
                ownProblem = error.localizedDescription
            }
        }
    }
}
