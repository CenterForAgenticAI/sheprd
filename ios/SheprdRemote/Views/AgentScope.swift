import SheprdRemoteCore
import SwiftUI

/// The repository or workspace the agent lists show, kept on this phone and
/// shared by its windows. Read it through `AppModel.agentScope`: the
/// workspace may have closed since.
@MainActor
@Observable
final class AgentScopeStore {
    private static let key = "agentScope"

    var scope: AgentScope? {
        didSet { UserDefaults.standard.set(scope.flatMap { try? JSONEncoder().encode($0) }, forKey: Self.key) }
    }

    init() {
        scope = UserDefaults.standard.data(forKey: Self.key).flatMap { try? JSONDecoder().decode(AgentScope.self, from: $0) }
    }
}

extension AppModel {
    /// The scope the agent lists show, while a workspace on a computer the
    /// tag filter leaves still falls in it. One the tag or computer chosen
    /// since hides would otherwise empty the list, with no choice left in
    /// the menu to clear it; it applies again once its computer shows.
    var agentScope: AgentScope? {
        AgentScope.active(agentScopeStore.scope, among: shownHomes)
    }

    /// Whether the agent lists show what runs in `workspace` on `computer`:
    /// a computer the tag filter leaves, in the chosen repository or
    /// workspace. Read once per list, not per row.
    func agentListFilter() -> (Computer, Home.Workspace) -> Bool {
        let shown = tagFilter.shown(among: shownComputers)
        let scope = agentScope
        return { computer, workspace in
            shown.contains(computer.device) && scope?.contains(workspace, on: computer.device) != false
        }
    }

    /// The homes of the computers the tag filter leaves, which the scopes
    /// offered and applied come from.
    var shownHomes: [(device: String, home: Home)] {
        let shown = tagFilter.shown(among: shownComputers)
        return fleet.machines.compactMap { machine in
            guard shown.contains(machine.id), let home = machine.home else { return nil }
            return (machine.id, home)
        }
    }
}

/// Narrows Home's and the iPad sidebar's agents, from beside their sort
/// menu: to the computers with a tag, to one computer, and to a repository
/// or one of its workspaces. Filled while any of them applies.
///
/// It reads the computers and workspaces here and hands the menu only
/// their names: they change with every agent's status, and a menu drawn
/// again while open jumps back to its top.
struct AgentFilterMenu: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        AgentFilterMenuContent(choices: choices).equatable()
    }

    private var choices: AgentFilterChoices {
        let computers = model.shownComputers
        let tag = ComputerTags.active(model.tagFilter.tag, among: computers)
        return AgentFilterChoices(
            tags: ComputerTags.all(in: computers),
            tag: tag,
            hosts: computers.filter { $0.matches(tag: tag) }.map { .init(device: $0.device, name: model.displayName($0)) },
            device: ComputerTags.active(device: model.tagFilter.device, tag: tag, among: computers),
            scope: model.agentScope,
            repositories: AgentScope.choices(among: model.shownHomes).map { choice in
                .init(name: choice.name, scope: choice.scope, places: choice.places.map { .init(title: label($0, in: choice), scope: $0.scope) })
            }
        )
    }

    /// The workspace's branch when it is the repository's own checkout, as
    /// the Workspaces tab shows it, and its computer when the repository is
    /// on more than one.
    private func label(_ place: AgentScope.Place, in choice: AgentScope.Choice) -> String {
        let workspace = place.workspace
        let name = workspace.label == choice.name ? workspace.branch ?? workspace.label : workspace.label
        guard Set(choice.places.map(\.device)).count > 1,
              let computer = model.shownComputers.first(where: { $0.device == place.device }) else { return name }
        return "\(name) · \(model.displayName(computer))"
    }
}

/// What the agent filter offers and has chosen, by name.
private struct AgentFilterChoices: Equatable {
    struct Host: Equatable {
        var device: String
        var name: String
    }

    struct Repository: Equatable {
        var name: String
        var scope: AgentScope
        var places: [Place]
    }

    struct Place: Equatable {
        var title: String
        var scope: AgentScope
    }

    var tags: [String]
    var tag: String?
    var hosts: [Host]
    var device: String?
    var scope: AgentScope?
    var repositories: [Repository]

    var filtered: Bool { tag != nil || device != nil || scope != nil }
}

/// The agent filter's menu, drawn again only when its choices change. It
/// reads the model only when one is picked.
private struct AgentFilterMenuContent: View, Equatable {
    @Environment(AppModel.self) private var model
    let choices: AgentFilterChoices

    nonisolated static func == (a: Self, b: Self) -> Bool { a.choices == b.choices }

    var body: some View {
        let tag = choices.tag
        let scope = choices.scope
        Menu {
            Button("Show All Agents", systemImage: "xmark.circle") {
                withAnimation(.snappy) {
                    model.tagFilter.tag = nil
                    model.tagFilter.device = nil
                    model.agentScopeStore.scope = nil
                }
            }
            .disabled(!choices.filtered)
            if !choices.tags.isEmpty {
                Section("Tags") {
                    ForEach(choices.tags, id: \.self) { name in
                        toggle(name, on: name == tag) { model.tagFilter.choose(tag: $0 ? name : nil, among: model.shownComputers) }
                    }
                }
            }
            if choices.hosts.count > 1 {
                Section("Computers") {
                    ForEach(choices.hosts, id: \.device) { host in
                        toggle(host.name, on: host.device == choices.device) {
                            model.tagFilter.device = $0 ? host.device : nil
                        }
                    }
                }
            }
            if !choices.repositories.isEmpty {
                Section("Repositories") {
                    ForEach(choices.repositories, id: \.name) { repository in
                        let chosen = scope == repository.scope || repository.places.contains { $0.scope == scope }
                        Menu {
                            option("All of \(repository.name)", scope: repository.scope, active: scope)
                            Section {
                                ForEach(repository.places, id: \.scope) { place in
                                    option(place.title, scope: place.scope, active: scope)
                                }
                            }
                        } label: {
                            Label(repository.name, systemImage: chosen ? "checkmark" : "folder")
                        }
                    }
                }
            }
        } label: {
            Image(systemName: choices.filtered ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle")
        }
        .accessibilityLabel(choices.filtered ? "Filter agents, filtered" : "Filter agents")
        .disabled(!choices.filtered && choices.tags.isEmpty && choices.hosts.count < 2 && choices.repositories.isEmpty)
    }

    private func toggle(_ title: String, on: Bool, set: @escaping (Bool) -> Void) -> some View {
        Toggle(title, isOn: Binding(get: { on }, set: { value in withAnimation(.snappy) { set(value) } }))
    }

    private func option(_ title: String, scope: AgentScope, active: AgentScope?) -> some View {
        toggle(title, on: active == scope) { model.agentScopeStore.scope = $0 ? scope : nil }
    }
}
