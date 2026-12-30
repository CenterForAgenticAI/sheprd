import SheprdRemoteCore
import SwiftUI

/// Picks what the chat's agent acts as, from the roles of the computer it
/// runs on. With roles off in Settings (`enabled`), a chat already in one can
/// only keep it or end it.
struct RoleSheet: View {
    enum Offered {
        case loading
        case failed(String)
        case listed([RoleBrief])
    }

    @Environment(\.dismiss) private var dismiss
    let current: AgentRole?
    let enabled: Bool
    let load: @MainActor () async throws -> RoleList
    let pick: (RoleBrief?) -> Void
    @State private var offered = Offered.loading
    @State private var attempt = 0

    var body: some View {
        NavigationStack {
            List {
                RoleChoices(offered: offered, current: current, enabled: enabled, retry: { attempt += 1 }) { picked in
                    pick(picked)
                    dismiss()
                }
            }
            .navigationTitle("Role")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
        .task(id: attempt) { await read() }
    }

    private func read() async {
        offered = .loading
        do {
            offered = .listed(try await load().roles)
        } catch RemoteError.status(404, _) {
            offered = .failed(String(localized: "Update Sheprd on this computer to pick a role."))
        } catch {
            if !Task.isCancelled { offered = .failed(error.localizedDescription) }
        }
    }
}

/// The sheet's sections, apart from the sheet so the catalog can draw them.
struct RoleChoices: View {
    let offered: RoleSheet.Offered
    let current: AgentRole?
    let enabled: Bool
    let retry: () -> Void
    let pick: (RoleBrief?) -> Void
    @State private var showsInstructions = false

    private var listed: [RoleBrief] {
        if case let .listed(roles) = offered { roles } else { [] }
    }

    /// The current role as the computer has it.
    private var acting: RoleBrief? { listed.first { $0.id == current?.id } }

    var body: some View {
        Section {
            RoleChoiceRow(role: nil, name: String(localized: "No role"), detail: String(localized: "Your prompts as they are"), selected: current == nil) { pick(nil) }
            // One since removed from the computer, or not yet loaded, still
            // shows as the current one.
            if let current, acting == nil {
                RoleChoiceRow(role: current, name: current.name, selected: true, pick: nil)
            }
            ForEach(enabled ? listed : acting.map { [$0] } ?? []) { brief in
                RoleChoiceRow(role: brief.role, name: brief.name, mode: brief.modeLabel, detail: brief.summary, selected: brief.id == current?.id) { pick(brief) }
            }
            switch offered {
            case .loading:
                ProgressView().frame(maxWidth: .infinity).accessibilityLabel("Loading the roles")
            case let .failed(reason):
                HStack {
                    Text(reason).font(.subheadline).foregroundStyle(.red)
                    Spacer(minLength: Tokens.Space.m)
                    Button("Try Again", action: retry)
                }
            case .listed:
                EmptyView()
            }
        } footer: {
            if case .listed = offered {
                Text(enabled
                    ? "Its instructions go with your next prompt. They guide the agent and do not restrict it."
                    : "Turn on Agent Roles in Settings > Chats to pick another.")
            }
        }
        if let acting {
            Section {
                DisclosureGroup(isExpanded: $showsInstructions) {
                    Text(verbatim: acting.instructions.trimmingCharacters(in: .whitespacesAndNewlines))
                        .font(.subheadline)
                        .textSelection(.enabled)
                } label: {
                    Text(showsInstructions ? "Hide instructions" : "Show instructions")
                }
            }
        }
    }
}

private struct RoleChoiceRow: View {
    let role: AgentRole?
    let name: String
    var mode: String?
    var detail = ""
    let selected: Bool
    let pick: (() -> Void)?

    var body: some View {
        Button { pick?() } label: {
            HStack(spacing: Tokens.Space.l) {
                // No role has no badge, but its words line up with the others.
                if let role { RoleBadge(role: role) } else { Color.clear.frame(width: Tokens.Size.agentIconMedium, height: Tokens.Size.agentIconMedium) }
                VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                    title
                    if !detail.isEmpty {
                        Text(verbatim: detail).font(.subheadline).foregroundStyle(.secondary).lineLimit(2)
                    }
                }
                Spacer(minLength: 0)
                if selected { Image(systemName: "checkmark").fontWeight(.semibold).foregroundStyle(.tint) }
            }
            .frame(minHeight: Tokens.Size.tapTargetIOS)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(pick == nil)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("role-\(role?.id ?? "none")")
        .accessibilityAddTraits(selected ? .isSelected : [])
    }

    private var title: Text {
        let name = Text(verbatim: name).fontWeight(.semibold)
        guard let mode else { return name }
        return Text("\(name)\(Text(verbatim: " · \(mode)").foregroundStyle(.secondary))")
    }
}
