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
/// The computers and workspaces change with every agent's status; it is a
/// `StableMenu`, replaced only when what it offers changes, so an open menu
/// stays where it was scrolled.
struct AgentFilterMenu: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        let choices = choices
        StableMenu(
            systemImage: choices.filtered ? "line.3.horizontal.decrease.circle.fill" : "line.3.horizontal.decrease.circle",
            accessibilityLabel: choices.filtered ? "Filter agents, filtered" : "Filter agents",
            isDisabled: !choices.filtered && choices.tags.isEmpty && choices.hosts.count < 2 && choices.repositories.isEmpty,
            entries: entries(choices)
        )
    }

    private func entries(_ choices: AgentFilterChoices) -> [MenuEntry] {
        let model = self.model
        let tag = choices.tag
        let scope = choices.scope
        func toggle(_ title: String, on: Bool, set: @escaping (Bool) -> Void) -> MenuEntry {
            .toggle(title, isOn: on) { value in withAnimation(.snappy) { set(value) } }
        }
        func option(_ title: String, scope chosen: AgentScope) -> MenuEntry {
            toggle(title, on: scope == chosen) { model.agentScopeStore.scope = $0 ? chosen : nil }
        }
        var entries: [MenuEntry] = [
            .button("Show All Agents", systemImage: "xmark.circle", isDisabled: !choices.filtered) {
                withAnimation(.snappy) {
                    model.tagFilter.tag = nil
                    model.tagFilter.device = nil
                    model.agentScopeStore.scope = nil
                }
            },
        ]
        if !choices.tags.isEmpty {
            entries.append(.section("Tags", choices.tags.map { name in
                toggle(name, on: name == tag) { model.tagFilter.choose(tag: $0 ? name : nil, among: model.shownComputers) }
            }))
        }
        if choices.hosts.count > 1 {
            entries.append(.section("Computers", choices.hosts.map { host in
                toggle(host.name, on: host.device == choices.device) { model.tagFilter.device = $0 ? host.device : nil }
            }))
        }
        if !choices.repositories.isEmpty {
            entries.append(.section("Repositories", choices.repositories.map { repository in
                let chosen = scope == repository.scope || repository.places.contains { $0.scope == scope }
                return .submenu(repository.name, systemImage: chosen ? "checkmark" : "folder", [
                    option("All of \(repository.name)", scope: repository.scope),
                    .section(nil, repository.places.map { option($0.title, scope: $0.scope) }),
                ])
            }))
        }
        return entries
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
