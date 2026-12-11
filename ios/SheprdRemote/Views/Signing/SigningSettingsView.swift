import SheprdRemoteCore
import SwiftUI
import UIKit

/// Settings > Commit Signing: this device's key, the steps to have GitHub
/// know it, the computers that ask it, and what was signed.
struct SigningSettingsView: View {
    @Environment(AppModel.self) private var model
    @Environment(\.openURL) private var openURL
    @State private var copied = false
    @State private var email = ""
    @State private var problem: String?
    @State private var removing = false

    private var store: SigningStore { model.signing }
    private var thisDevice: String { UIDevice.current.model }
    private static let gitHub = URL(string: "https://github.com/settings/ssh/new")
    private static let gitHubKeys = URL(string: "https://github.com/settings/keys")

    var body: some View {
        List {
            if let problem {
                Section { Text(verbatim: problem).foregroundStyle(Tokens.ToneInk.attention) }
            }
            if let key = store.key {
                waiting
                keySection(SSHSignature.publicKey(key), fingerprint: SSHSignature.fingerprint(key))
                emails
                computers
                history
                Section {
                    Button("Stop Signing on This \(thisDevice)", role: .destructive) { removing = true }
                }
            } else {
                setUp
            }
        }
        .navigationTitle("Commit Signing")
        .navigationBarTitleDisplayMode(.inline)
        .confirmationDialog("Stop signing on this \(thisDevice)?", isPresented: $removing, titleVisibility: .visible) {
            Button("Delete Key", role: .destructive) { remove() }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text("Its key is deleted. Commits it signed stay Verified. Also remove the key on GitHub.")
        }
    }

    private var setUp: some View {
        Section {
            Button("Set Up Signing", systemImage: "signature") { make() }
                .disabled(!SigningKey.canMake)
        } footer: {
            if SigningKey.canMake {
                Text("Approve your agents' commits here with \(VaultKeys.biometryName). The key is made in this \(thisDevice) and never leaves it.")
            } else {
                Text("Set up \(VaultKeys.biometryName) in the Settings app first. Signing has no passcode fallback.")
            }
        }
    }

    @ViewBuilder
    private var waiting: some View {
        if !store.pending.isEmpty {
            Section("Waiting") {
                ForEach(store.pending) { one in
                    Button { store.open(one.id) } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: one.object.subject).foregroundStyle(.primary)
                            Text(verbatim: one.request.computer).font(.footnote).foregroundStyle(.secondary)
                        }
                    }
                }
            }
        }
    }

    private func keySection(_ key: String, fingerprint: String) -> some View {
        Section {
            VStack(alignment: .leading, spacing: 2) {
                Text("Fingerprint")
                Text(verbatim: fingerprint).font(.caption.monospaced()).foregroundStyle(.secondary).textSelection(.enabled)
            }
            Button(copied ? "Copied" : "Copy Public Key", systemImage: copied ? "checkmark" : "doc.on.doc") {
                UIPasteboard.general.string = key
                copied = true
                Feedback.shared.touch(.select)
            }
            Button("Add It on GitHub", systemImage: "arrow.up.right.square") {
                if let url = Self.gitHub { openURL(url) }
            }
        } header: {
            Text("Key")
        } footer: {
            Text("On GitHub, choose the key type “Signing Key”. Until it is added there, commits show as Unverified.")
        }
    }

    private var emails: some View {
        Section {
            ForEach(store.emails, id: \.self) { Text(verbatim: $0) }
                .onDelete { store.emails.remove(atOffsets: $0) }
            TextField("Add an email", text: $email)
                .textInputAutocapitalization(.never).autocorrectionDisabled().keyboardType(.emailAddress)
                .onSubmit(addEmail)
        } header: {
            Text("You Commit As")
        } footer: {
            Text("A commit by anyone else shows a warning. With none listed, the first commit you sign fills it in.")
        }
    }

    private var computers: some View {
        Section {
            ForEach(model.computers, id: \.device) { computer in
                LabeledContent(computer.name) { Text(verbatim: state(of: computer.device)) }
            }
        } header: {
            Text("Computers")
        } footer: {
            Text("They ask for commits that Git there is set to sign, in chats started from now on. A chat already open signs as before.")
        }
    }

    private func state(of device: String) -> String {
        switch store.enrollments[device] {
        case .enrolled: String(localized: "Ready")
        case .sending: String(localized: "Sending key…")
        case .unsupported: String(localized: "Update Sheprd")
        case let .failed(message): message
        case nil: String(localized: "Offline")
        }
    }

    @ViewBuilder
    private var history: some View {
        if !store.log.entries.isEmpty {
            Section("History") {
                ForEach(store.log.entries.prefix(50)) { entry in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: entry.subject).lineLimit(2)
                        HStack(spacing: 4) {
                            Text(word(entry.outcome)).foregroundStyle(ink(entry.outcome))
                            Text(verbatim: "· \(entry.computer)")
                            Spacer(minLength: 8)
                            Text(entry.date, format: .relative(presentation: .named))
                        }
                        .font(.footnote).foregroundStyle(.secondary)
                    }
                    .accessibilityElement(children: .combine)
                }
            }
        }
    }

    private func word(_ outcome: SigningLog.Outcome) -> LocalizedStringKey {
        switch outcome {
        case .signed: "Signed"
        case .denied: "Denied"
        case .unsigned: "Committed unsigned"
        }
    }

    private func ink(_ outcome: SigningLog.Outcome) -> Color {
        switch outcome {
        case .signed: Tokens.ToneInk.ready
        case .denied: Tokens.ToneInk.attention
        case .unsigned: Tokens.ToneInk.held
        }
    }

    private func addEmail() {
        let text = email.trimmingCharacters(in: .whitespacesAndNewlines)
        guard text.contains("@"), !store.emails.contains(text) else { return }
        store.emails.append(text)
        email = ""
    }

    private func make() {
        problem = nil
        do { try store.makeKey() } catch { problem = error.localizedDescription }
    }

    private func remove() {
        problem = nil
        let devices = model.computers.map(\.device)
        Task {
            do {
                try await store.removeKey(model.fleet, computers: devices)
                if let url = Self.gitHubKeys { openURL(url) }
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
