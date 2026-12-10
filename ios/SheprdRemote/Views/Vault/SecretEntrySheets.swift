import SheprdRemoteCore
import SwiftUI
import UIKit

/// "Enter once": a value typed for one request, in a secure field or a
/// visible multi-line one for keys and certificates, sent once and kept
/// only when "Save to vault" is on.
struct SecretEntrySheet: View {
    @Environment(\.dismiss) private var dismiss
    let request: VaultRequest
    /// Whether the value may be saved: the vault opens, and has no entry
    /// with the key's name.
    let canSave: Bool
    let onSend: @MainActor (VaultSecret, Bool) -> Void
    @State private var value = ""
    @State private var multiline = false
    @State private var save = false

    var body: some View {
        Form {
            Section {
                Group {
                    if multiline {
                        TextField("Value", text: $value, axis: .vertical)
                            .lineLimit(3...12)
                            .privacySensitive()
                    } else {
                        SecureField("Value", text: $value)
                    }
                }
                .font(.body.monospaced())
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .accessibilityLabel("Value")
                Toggle("Several lines, shown as typed", isOn: $multiline)
                if let problem { Text(problem).font(.footnote).foregroundStyle(.red) }
            } header: {
                Text(verbatim: request.key)
            } footer: {
                Text("Goes to \(request.dest) on \(request.computer).")
            }
            Section {
                Toggle("Save to vault", isOn: $save).disabled(!canSave)
            } footer: {
                if !canSave {
                    Text("The vault cannot take \(request.key) now: it is locked, full, or already has a secret by this name.")
                } else if save {
                    Text("Saved as \(request.key) for this computer once it is written; \(VaultKeys.biometryName) asks to seal it.")
                } else {
                    Text("Sent once, then forgotten on this \(UIDevice.current.model).")
                }
            }
        }
        .navigationTitle("Enter Once")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button("Cancel") { dismiss() }
            }
            ToolbarItem(placement: .confirmationAction) {
                Button("Send") { send() }.disabled(secret == nil || problem != nil)
            }
        }
        // The typed value lives no longer than the sheet.
        .onDisappear { value = "" }
        .vaultShielded()
    }

    private var secret: VaultSecret? { value.isEmpty ? nil : VaultSecret(value) }

    private var problem: String? {
        guard let secret else { return nil }
        do { try VaultRules.checkValue(secret) } catch { return error.localizedDescription }
        return nil
    }

    private func send() {
        guard let secret, problem == nil else { return }
        // The card shows the step at once; the sheet closes with it.
        onSend(secret, save && canSave)
        value = ""
        dismiss()
    }
}

/// "Choose from vault…": every entry, each saying why it is not offered
/// for this request, so picking one outside its scope is a choice made
/// with the computer, key, and destination in view.
struct VaultChooseSheet: View {
    @Environment(\.dismiss) private var dismiss
    let request: VaultRequest
    let device: String
    let entries: [VaultEntry]
    let onPick: @MainActor (VaultEntry) -> Void

    var body: some View {
        List {
            Section {
                ForEach(entries) { entry in
                    Button {
                        onPick(entry)
                        dismiss()
                    } label: {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(verbatim: entry.name).font(.body.monospaced()).foregroundStyle(.primary)
                            if !entry.label.isEmpty {
                                Text(verbatim: entry.label).font(.footnote).foregroundStyle(.secondary)
                            }
                            let misses = VaultMatch.misses(entry, for: request, device: device)
                            if !misses.isEmpty {
                                Text(verbatim: misses.map { $0.words(key: request.key) }.joined(separator: " · "))
                                    .font(.caption)
                                    .foregroundStyle(.orange)
                            }
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                }
            } header: {
                Text("Send as \(request.key) to \(request.dest) on \(request.computer)")
            } footer: {
                Text("The value is sent under the requested name. \(VaultKeys.biometryName) asks before it opens.")
            }
        }
        .navigationTitle("Choose from Vault")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button("Cancel") { dismiss() }
            }
        }
        .vaultShielded()
    }
}
