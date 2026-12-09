import SheprdRemoteCore
import SwiftUI
import UIKit

/// Adds a secret (`editing` nil) or edits one. The value is typed into a
/// secure field, or a visible multi-line one for keys and certificates,
/// which a secure field would flatten to one line; when editing, leaving it
/// empty keeps the sealed value.
struct VaultEditor: View {
    @Environment(AppModel.self) private var model
    @Environment(\.dismiss) private var dismiss
    let store: VaultStore
    let editing: VaultEntry?
    @State private var draft = VaultDraft()
    @State private var value = ""
    @State private var multiline = false
    @State private var newRepository = ""
    @State private var saving = false
    @State private var problem: String?
    @State private var loaded = false

    var body: some View {
        Form {
            Section {
                TextField("NAME", text: $draft.name)
                    .font(.body.monospaced())
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                    .accessibilityLabel("Name")
                if let nameProblem { Text(nameProblem).font(.footnote).foregroundStyle(.red) }
                TextField("Label", text: $draft.label)
            } header: {
                Text("Name")
            } footer: {
                Text("The environment variable it becomes: letters, digits, and underscores.")
            }
            Section {
                Group {
                    if multiline {
                        TextField(editing == nil ? "Value" : "Unchanged", text: $value, axis: .vertical)
                            .lineLimit(3...12)
                            .privacySensitive()
                    } else {
                        SecureField(editing == nil ? "Value" : "Unchanged", text: $value)
                    }
                }
                .font(.body.monospaced())
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .accessibilityLabel("Value")
                Toggle("Several lines, shown as typed", isOn: $multiline)
                if let valueProblem { Text(valueProblem).font(.footnote).foregroundStyle(.red) }
            } header: {
                Text("Value")
            } footer: {
                Text(editing == nil
                    ? "Sealed on this \(UIDevice.current.model) with \(VaultKeys.biometryName)."
                    : "Leave empty to keep the current value.")
            }
            VaultScopeSection(scope: $draft.scope, computers: model.computers, newRepository: $newRepository)
            Section("Note") {
                TextField("Where it comes from, when it expires", text: $draft.note, axis: .vertical)
                    .lineLimit(2...6)
            }
            if let problem {
                Section { Text(problem).foregroundStyle(.red) }
            }
        }
        .navigationTitle(editing == nil ? "Add Secret" : "Edit Secret")
        .navigationBarTitleDisplayMode(.inline)
        .interactiveDismissDisabled(saving)
        .toolbar {
            ToolbarItem(placement: .cancellationAction) {
                Button("Cancel") { dismiss() }.disabled(saving)
            }
            ToolbarItem(placement: .confirmationAction) {
                if saving {
                    ProgressView()
                } else {
                    Button("Save") { save() }.disabled(!canSave)
                }
            }
        }
        .onAppear {
            guard !loaded else { return }
            loaded = true
            if let editing { draft = editing.draft }
        }
        // The typed value lives no longer than the sheet.
        .onDisappear { value = "" }
        .vaultShielded()
    }

    private var secret: VaultSecret? { value.isEmpty ? nil : VaultSecret(value) }

    private var nameProblem: String? {
        let name = draft.normalized().name
        guard !name.isEmpty else { return nil }
        if !VaultRules.isValidName(name) { return VaultError.nameInvalid.localizedDescription }
        if !store.vault.isNameFree(name, for: editing?.id) { return VaultError.nameTaken.localizedDescription }
        return nil
    }

    private var valueProblem: String? {
        guard let secret else { return nil }
        do { try VaultRules.checkValue(secret) } catch { return error.localizedDescription }
        return nil
    }

    private var canSave: Bool {
        !draft.normalized().name.isEmpty && nameProblem == nil && valueProblem == nil && (editing != nil || secret != nil)
    }

    private func save() {
        // Pending at once; the biometric sheet, when needed, comes next.
        saving = true
        problem = nil
        var draft = draft
        if !newRepository.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            draft.scope.repositories.append(newRepository)
        }
        let secret = secret
        Task {
            do {
                try await store.save(editing?.id, draft: draft, value: secret)
                value = ""
                dismiss()
            } catch VaultKeys.Failure.cancelled {
                // Kept as typed, to save again.
            } catch {
                problem = error.localizedDescription
            }
            saving = false
        }
    }
}

/// Who may be offered the secret: any computer, or the paired ones picked
/// by device id, and the repositories it belongs to.
private struct VaultScopeSection: View {
    @Binding var scope: VaultScope
    let computers: [Computer]
    @Binding var newRepository: String

    var body: some View {
        Section {
            Toggle("Any Computer", isOn: $scope.anyComputer)
            if !scope.anyComputer {
                ForEach(choices, id: \.self) { device in
                    Button {
                        toggle(device)
                    } label: {
                        HStack {
                            VStack(alignment: .leading) {
                                Text(verbatim: computers.displayName(forDevice: device) ?? device).foregroundStyle(.primary)
                                if computers.displayName(forDevice: device) == nil {
                                    Text("Not paired").font(.footnote).foregroundStyle(.secondary)
                                }
                            }
                            Spacer()
                            if scope.computers.contains(device) {
                                Image(systemName: "checkmark").foregroundStyle(.tint).fontWeight(.semibold)
                            }
                        }
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                }
            }
        } header: {
            Text("Computers")
        } footer: {
            Text(scope.anyComputer
                ? "Offered to every computer paired with this \(UIDevice.current.model)."
                : "Offered only to the computers ticked. With none, every send asks.")
        }
        Section {
            ForEach(scope.repositories, id: \.self) { repository in
                Text(verbatim: repository).lineLimit(1).truncationMode(.middle)
            }
            .onDelete { scope.repositories.remove(atOffsets: $0) }
            HStack {
                TextField("https://github.com/owner/repo", text: $newRepository)
                    .keyboardType(.URL)
                    .textInputAutocapitalization(.never)
                    .autocorrectionDisabled()
                    .onSubmit(addRepository)
                Button("Add", action: addRepository)
                    .disabled(newRepository.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        } header: {
            Text("Repositories")
        } footer: {
            Text("Limits it to chats in these repositories, by remote URL. With none, any repository.")
        }
    }

    /// Paired computers, then any saved device id no longer paired, so
    /// editing never drops one silently.
    private var choices: [String] {
        let paired = computers.map(\.device)
        return paired + scope.computers.filter { !paired.contains($0) }
    }

    private func toggle(_ device: String) {
        if let index = scope.computers.firstIndex(of: device) {
            scope.computers.remove(at: index)
        } else {
            scope.computers.append(device)
        }
    }

    private func addRepository() {
        let repository = newRepository.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !repository.isEmpty else { return }
        if !scope.repositories.contains(repository) { scope.repositories.append(repository) }
        newRepository = ""
    }
}
