import SheprdRemoteCore
import SwiftUI

struct HostSettings: Decodable, Sendable {
    let platform: String
    let revision: String
    let fields: [Field]

    private enum CodingKeys: CodingKey { case platform, revision, fields }

    init(from decoder: Decoder) throws {
        let data = try decoder.container(keyedBy: CodingKeys.self)
        platform = try data.decode(String.self, forKey: .platform)
        revision = try data.decode(String.self, forKey: .revision)
        fields = try data.decode([Field].self, forKey: .fields)
        guard fields.count <= 128, fields.allSatisfy({ $0.options.count <= 64 }) else {
            throw DecodingError.dataCorruptedError(
                forKey: .fields, in: data, debugDescription: "Too many settings or choices."
            )
        }
    }

    static let maxBytes = 128 * 1024

    /// Count the actual bytes too, including chunked and compressed responses.
    static func readResponse<S: AsyncSequence>(_ bytes: S, expectedLength: Int64) async throws -> Data
    where S.Element == UInt8 {
        guard expectedLength <= maxBytes else { throw URLError(.dataLengthExceedsMaximum) }
        var data = Data()
        for try await byte in bytes {
            guard data.count < maxBytes else { throw URLError(.dataLengthExceedsMaximum) }
            data.append(byte)
        }
        return data
    }

    enum Value: Hashable, Codable, Sendable {
        case toggle(Bool), number(Int), name(String)

        init(from decoder: Decoder) throws {
            let data = try decoder.singleValueContainer()
            if let value = try? data.decode(Bool.self) { self = .toggle(value) }
            else if let value = try? data.decode(Int.self) { self = .number(value) }
            else { self = .name(try data.decode(String.self)) }
        }

        func encode(to encoder: Encoder) throws {
            var data = encoder.singleValueContainer()
            switch self {
            case let .toggle(value): try data.encode(value)
            case let .number(value): try data.encode(value)
            case let .name(value): try data.encode(value)
            }
        }
    }

    struct Choice: Decodable, Sendable {
        let title: String
        let value: Value
    }

    struct Field: Decodable, Sendable {
        let key, title, page, group: String
        let value: Value?
        let options: [Choice]

        func matches(_ query: String) -> Bool {
            query.isEmpty || [key, title, page, group].contains { $0.localizedCaseInsensitiveContains(query) }
        }

        func label(_ selected: Value?) -> String {
            if let option = options.first(where: { $0.value == selected }) { return option.title }
            if case let .number(n) = selected { return n.formatted() }
            return "Custom"
        }
    }

    struct FieldGroup {
        let title: String
        var rows: [Field]
    }

    func groups(page: String?, query: String) -> [FieldGroup] {
        var groups: [FieldGroup] = []
        for field in fields where (page == nil || field.page == page) && field.matches(query) {
            let title = page == nil ? "\(field.page) · \(field.group)" : field.group
            if groups.last?.title != title { groups.append(FieldGroup(title: title, rows: [])) }
            groups[groups.count - 1].rows.append(field)
        }
        return groups
    }

    struct Edit: Encodable, Sendable {
        let key: String
        let value: Value
        let revision: String
    }
}

extension RemoteClient {
    func hostSettings(_ edit: HostSettings.Edit?, bearer: String) async throws -> HostSettings {
        guard let url = URL(string: origin + "/api/v2/host-settings") else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        if let edit {
            request.httpMethod = "POST"
            request.httpBody = try JSONEncoder().encode(edit)
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        }
        let (bytes, response) = try await session.bytes(for: Self.tagged(request))
        defer { bytes.task.cancel() }
        let data = try await HostSettings.readResponse(bytes, expectedLength: response.expectedContentLength)
        return try decode(data, response)
    }
}

/// The index and the pushed page share one host and at most one pending edit.
/// A read from a previous selection cannot populate the current form.
@MainActor @Observable
final class HostSettingsEditor {
    private(set) var device: String
    private(set) var snapshot: HostSettings?
    // Retain the push links while switching computers on a detail page.
    private(set) var pages: [String] = []
    private(set) var pending: HostSettings.Edit?
    private(set) var busy = false
    private(set) var saved = false
    private(set) var problem: String?
    private(set) var conflict = false
    private var generation = 0
    private var connection: UUID?

    init(device: String) { self.device = device }

    func follow(_ machine: Fleet.Machine?, fleet: Fleet) {
        guard case .online = machine?.status else {
            if busy && pending != nil { problem = "Disconnected before the save was confirmed. Reload to check." }
            generation += 1
            connection = nil
            busy = false
            saved = false
            return
        }
        guard !busy, pending == nil else { return }
        guard connection != machine?.connectionID || (snapshot == nil && problem == nil) else { return }
        connection = machine?.connectionID
        request(nil, fleet: fleet)
    }

    func select(_ id: String) {
        guard id != device, !busy || pending == nil else { return }
        generation += 1
        device = id
        snapshot = nil
        pending = nil
        connection = nil
        problem = nil
        busy = false
        saved = false
        conflict = false
    }

    func request(_ edit: HostSettings.Edit?, fleet: Fleet) {
        guard let ticket = begin(edit) else { return }
        let id = device
        Task {
            guard ticket == generation else { return }
            do {
                let response = try await fleet.call(id) { client, bearer in
                    try await client.hostSettings(edit, bearer: bearer)
                }
                finish(ticket, result: .success(response))
            } catch {
                finish(ticket, result: .failure(error))
            }
        }
    }

    func begin(_ edit: HostSettings.Edit?) -> Int? {
        guard !busy else { return nil }
        if let edit, conflict || edit.revision != snapshot?.revision { return nil }
        generation += 1
        busy = true
        saved = false
        conflict = false
        problem = nil
        pending = edit
        return generation
    }

    func finish(_ ticket: Int, result: Result<HostSettings, Error>) {
        guard ticket == generation, busy else { return }
        busy = false
        switch result {
        case let .success(value):
            snapshot = value
            var seen = Set<String>()
            pages = value.fields.compactMap { seen.insert($0.page).inserted ? $0.page : nil }
            saved = pending != nil
            pending = nil
        case let .failure(error):
            switch error {
            case RemoteError.status(404, _):
                problem = "Update Sheprd on this computer to edit its settings."
            case RemoteError.status(409, _):
                conflict = true
                problem = "Settings changed on the computer. Reload and make your change again."
            default:
                problem = error.localizedDescription
            }
        }
    }
}

struct RemoteSettingsView: View {
    @State private var editor: HostSettingsEditor

    init(device: String) {
        _editor = State(initialValue: HostSettingsEditor(device: device))
    }

    var body: some View {
        HostSettingsPage(editor: editor, page: nil)
    }
}

private struct HostSettingsPage: View {
    @Environment(AppModel.self) private var model
    let editor: HostSettingsEditor
    let page: String?
    @State private var query = ""

    private var machine: Fleet.Machine? { model.fleet.machines.first { $0.id == editor.device } }
    private var name: String { model.shownComputers.displayName(forDevice: editor.device) ?? "Unpaired computer" }
    private var online: Bool { if case .online = machine?.status { true } else { false } }

    var body: some View {
        VStack(spacing: 0) {
            hostMenu
            if let problem = editor.problem {
                VStack(spacing: Tokens.Space.xs) {
                    Text(problem).font(.footnote).foregroundStyle(.secondary)
                    HStack {
                        if let edit = editor.pending, !editor.conflict {
                            Button("Retry Save") { editor.request(edit, fleet: model.fleet) }
                        }
                        Button("Reload") { editor.request(nil, fleet: model.fleet) }
                    }
                    .buttonStyle(.bordered)
                    .disabled(!online || editor.busy)
                }.padding(.horizontal, Tokens.Space.xl)
            }
            if page == nil {
                settings.searchable(text: $query, prompt: "Search settings on \(name)")
            } else {
                settings
            }
        }
        .background(Color(uiColor: .systemGroupedBackground))
        .navigationTitle(page ?? "Remote Settings")
        .navigationBarTitleDisplayMode(.inline)
        .onChange(of: editor.device, initial: true) { editor.follow(machine, fleet: model.fleet) }
        .onChange(of: machine?.status) { editor.follow(machine, fleet: model.fleet) }
        .onChange(of: machine?.connectionID) { editor.follow(machine, fleet: model.fleet) }
    }

    private var hostMenu: some View {
        Menu {
            ForEach(model.shownComputers) { computer in
                let connected = model.fleet.machines.contains { item in
                    if case .online = item.status { item.id == computer.device } else { false }
                }
                Button {
                    editor.select(computer.device)
                } label: {
                    let title = model.displayName(computer)
                    if !connected { Label("\(title) · Offline", systemImage: "wifi.slash") }
                    else if computer.device == editor.device { Label(title, systemImage: "checkmark") }
                    else { Text(title) }
                }
                .disabled(!connected || DemoFleet.owns(computer.device))
            }
        } label: {
            HStack(spacing: Tokens.Space.l) {
                SettingsIcon(symbol: "desktopcomputer", color: .blue)
                VStack(alignment: .leading, spacing: Tokens.Space.xs) {
                    Text(name).font(.headline).foregroundStyle(.primary)
                    HStack {
                        if !online {
                            ComputerStatusLine(status: machine?.status ?? .revoked)
                        } else if editor.busy {
                            ProgressView().controlSize(.small)
                            Text(editor.pending == nil ? "Reading settings…" : "Saving changes…")
                        } else if editor.pending != nil {
                            Label("Change not confirmed", systemImage: "exclamationmark.triangle")
                        } else if editor.saved {
                            Label("All changes saved", systemImage: "checkmark.circle").foregroundStyle(.green)
                        } else if let snapshot = editor.snapshot {
                            Text("Connected · \(snapshot.platform)")
                        }
                    }.font(.subheadline).foregroundStyle(.secondary)
                }
                Spacer()
                Image(systemName: "chevron.up.chevron.down").foregroundStyle(.tint)
            }
            .padding(Tokens.Space.xl)
            .background(Color(uiColor: .secondarySystemGroupedBackground), in: RoundedRectangle(cornerRadius: Tokens.Radius.lg))
        }
        .buttonStyle(.plain)
        .disabled(editor.busy && editor.pending != nil)
        .padding(Tokens.Space.xl)
    }

    private var settings: some View {
        List {
            if page == nil && query.isEmpty && !editor.pages.isEmpty {
                categories
            } else if let snapshot = editor.snapshot {
                fields(snapshot)
            } else if !online {
                Text("Connect to \(name) to read its settings.").foregroundStyle(.secondary)
            }
        }
        .refreshable { @MainActor in
            guard online, editor.pending == nil else { return }
            editor.request(nil, fleet: model.fleet)
        }
    }

    private var categories: some View {
        ForEach(["", "Appearance", "Advanced"], id: \.self) { heading in
            Section(heading) {
                ForEach(editor.pages.filter { category($0).0 == heading }, id: \.self) { name in
                    let (_, symbol, color) = category(name)
                    NavigationLink {
                        HostSettingsPage(editor: editor, page: name)
                    } label: {
                        Label { Text(name) } icon: { SettingsIcon(symbol: symbol, color: color) }
                    }
                }
            }
        }
    }

    private func category(_ name: String) -> (String, String, Color) {
        switch name {
        case "General": ("", "gearshape.fill", .gray)
        case "Chat": ("", "bubble.left.and.bubble.right.fill", .green)
        case "Notifications": ("", "bell.badge.fill", .red)
        case "Sound": ("", "speaker.wave.2.fill", .orange)
        case "Theme": ("Appearance", "paintpalette.fill", .purple)
        case "Fonts": ("Appearance", "textformat", .blue)
        case "Sidebar": ("Appearance", "sidebar.left", .blue)
        case "Tabs & Panes": ("Appearance", "rectangle.split.2x1", .indigo)
        case "Status Bar": ("Appearance", "rectangle.bottomthird.inset.filled", .teal)
        case "Indicators": ("Appearance", "circle.circle.fill", .orange)
        default: ("Advanced", "flask.fill", .purple)
        }
    }

    @ViewBuilder
    private func fields(_ snapshot: HostSettings) -> some View {
        let groups = snapshot.groups(page: page, query: query)
        if groups.isEmpty { ContentUnavailableView.search(text: query) }
        ForEach(groups, id: \.title) { group in
            let rows = group.rows
            Section {
                ForEach(rows, id: \.key) { field in
                    control(field, revision: snapshot.revision)
                }
            } header: { Text(group.title) } footer: {
                if rows.contains(where: { $0.key == "chat.sleep_after" }) {
                    Text("Freezes idle Claude and Codex agents on Linux to free memory. Reopen a chat to resume.")
                }
            }
        }
    }

    @ViewBuilder
    private func control(_ field: HostSettings.Field, revision: String) -> some View {
        let selected = editor.pending?.key == field.key ? editor.pending?.value : field.value
        let device = editor.device
        let save: (HostSettings.Value) -> Void = { value in
            guard device == editor.device, revision == editor.snapshot?.revision,
                  online, editor.problem == nil, selected != value else { return }
            editor.request(.init(key: field.key, value: value, revision: revision), fleet: model.fleet)
        }
        Group {
            if case let .toggle(on) = selected {
                Toggle(isOn: Binding(get: { on }, set: { save(.toggle($0)) })) {
                    Text(field.title)
                    if field.key == "chat.auto_rename_spaces" {
                        Text("Sends chat excerpts to the same agent for naming.")
                    }
                }
            } else {
                Menu {
                    ForEach(field.options, id: \.value) { option in
                        Button { save(option.value) } label: {
                            if option.value == selected { Label(option.title, systemImage: "checkmark") }
                            else { Text(option.title) }
                        }
                    }
                } label: {
                    LabeledContent(field.title) {
                        Text(field.label(selected))
                        Image(systemName: "chevron.up.chevron.down")
                    }.foregroundStyle(.primary)
                }
            }
        }
        .disabled(!online || editor.busy || editor.problem != nil)
    }
}
