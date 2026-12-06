import SheprdRemoteCore
import SwiftUI
import UIKit

/// Share this session, as the desktop's dialog offers it: a read-only link
/// to the chat, made by its own computer over its relay. The person picks
/// what guests see and for how long, sees exactly that before sharing, and
/// can stop any share of the chat.
struct ShareSessionView: View {
    @Environment(AppModel.self) private var model
    let key: PaneKey

    @State private var choice = SessionShare.Choice()
    @State private var overview: SessionShare.Overview?
    @State private var preview: SessionShare.Preview?
    @State private var previewing = false
    @State private var created: SessionShare.Created?
    @State private var creating = false
    @State private var stopping: Set<UUID> = []
    @State private var copied = false
    @State private var problem: String?

    /// The parts of the choice the preview depends on; the card token is
    /// what the preview answers, not part of the question.
    private var previewKey: [String] {
        [choice.history.rawValue, "\(choice.includeTools)", choice.card.rawValue, "\(choice.lifetimeSecs)"]
    }

    private var canCreate: Bool {
        overview?.relay != nil && !creating && !previewing
            && (choice.card == .none || preview?.card?.token != nil)
    }

    var body: some View {
        Form {
            if let created {
                createdSection(created)
            }
            if let overview, !overview.active.isEmpty {
                activeSection(overview.active)
            }
            Section {
                Label {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("View only")
                        Text("Guests can read permitted messages. No prompts, approvals, files, or terminals.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                } icon: {
                    Image(systemName: "eye")
                }
            } header: { Text("Access") }

            Section {
                Picker("Conversation history", selection: $choice.history) {
                    Text("From this point").tag(SessionShare.History.fromNow)
                    Text("Entire conversation").tag(SessionShare.History.all)
                }
                .pickerStyle(.segmented)
                Toggle("Include tool text", isOn: $choice.includeTools)
            } header: {
                Text("Conversation history")
            } footer: {
                Text("File paths, diffs, images, and terminal handles always stay excluded.")
            }

            Section {
                Picker("Link expires in", selection: $choice.lifetimeSecs) {
                    ForEach(SessionShare.lifetimes, id: \.self) { seconds in
                        Text(Self.lifetimeName(seconds)).tag(seconds)
                    }
                }
                .pickerStyle(.segmented)
            } header: {
                Text("Link expires in")
            } footer: {
                Text("You can stop sharing earlier at any time.")
            }

            cardSection()
            previewSection()

            Section {
                Button(action: create) {
                    HStack {
                        Spacer()
                        if creating {
                            ProgressView()
                            Text("Creating link…")
                        } else {
                            Label("Create Invitation Link", systemImage: "link")
                        }
                        Spacer()
                    }
                    .font(.headline)
                }
                .disabled(!canCreate)
            } footer: {
                if overview != nil, overview?.relay == nil {
                    Text("No relay is set on this computer. Add one in Sheprd's Settings > Remote control to make a link.")
                }
            }

            if let problem {
                Section { Text(problem).font(.footnote).foregroundStyle(.red) }
            }
        }
        .navigationTitle("Share This Session")
        .navigationBarTitleDisplayMode(.inline)
        .task { await loadOverview() }
        .task(id: previewKey) { await loadPreview() }
    }

    // MARK: Sections

    private func createdSection(_ created: SessionShare.Created) -> some View {
        Section {
            Text(created.link)
                .font(.footnote.monospaced())
                .lineLimit(3)
                .truncationMode(.middle)
                .textSelection(.enabled)
            if let url = URL(string: created.link) {
                ShareLink(item: url) {
                    Label("Share Link…", systemImage: "square.and.arrow.up")
                }
            }
            Button {
                UIPasteboard.general.string = created.link
                copied = true
            } label: {
                Label(copied ? "Copied" : "Copy Link", systemImage: copied ? "checkmark" : "doc.on.doc")
            }
            .sensoryFeedback(.success, trigger: copied)
        } header: {
            Text("One-time invitation link")
        } footer: {
            Text("Anyone with this link can view this session until it expires.")
        }
    }

    private func activeSection(_ shares: [SessionShare.Summary]) -> some View {
        Section {
            ForEach(shares) { share in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(share.viewers == 1 ? "1 watching" : "\(share.viewers) watching")
                        Text(Self.describe(share)).font(.caption).foregroundStyle(.secondary)
                        Text("Ends \(share.expires, style: .relative)").font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if stopping.contains(share.share) {
                        ProgressView()
                    } else {
                        Button("Stop", role: .destructive) { stop(share) }
                            .buttonStyle(.bordered)
                    }
                }
            }
        } header: {
            Text("Active shares for this chat")
        }
    }

    @ViewBuilder
    private func cardSection() -> some View {
        Section {
            Picker("Link preview", selection: $choice.card) {
                Text("No image").tag(SessionShare.Card.none)
                Text("Activity").tag(SessionShare.Card.activity)
                Text("Transcript").tag(SessionShare.Card.transcript)
            }
            .pickerStyle(.segmented)
            if choice.card != .none {
                if let image = preview?.card?.data.flatMap(UIImage.init(data:)) {
                    Image(uiImage: image)
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                        .clipShape(.rect(cornerRadius: 10))
                        .accessibilityLabel("Link preview image")
                } else if previewing {
                    HStack { ProgressView(); Text("Drawing the link preview…").foregroundStyle(.secondary) }
                } else if preview != nil {
                    Text("This computer can't draw link previews yet.").foregroundStyle(.secondary)
                }
            }
        } header: {
            Text("Link preview")
        } footer: {
            if choice.card != .none {
                Text("Shown wherever the link is posted. Anyone with the link can see this image, and sites like X keep a copy.")
            }
        }
    }

    @ViewBuilder
    private func previewSection() -> some View {
        Section {
            if let preview {
                if preview.entries.isEmpty {
                    Text(choice.history == .fromNow
                         ? "No prior messages will be shared. Guests only see messages sent after the link is created."
                         : "No shareable messages yet.")
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(Array(preview.entries.enumerated()), id: \.offset) { _, entry in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(Self.roleName(entry.role)).font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                            Text(entry.text).font(.subheadline).lineLimit(4)
                        }
                    }
                }
            } else if previewing {
                HStack { ProgressView(); Text("Loading guest preview…").foregroundStyle(.secondary) }
            }
        } header: {
            if let preview {
                Text(preview.totalEntries == 1 ? "1 message visible to guests" : "\(preview.totalEntries) messages visible to guests")
            } else {
                Text("Guest preview")
            }
        } footer: {
            Text("Selected text is shared as written and is not automatically redacted.")
        }
    }

    // MARK: Actions

    private func loadOverview() async {
        #if DEBUG
        if key == .sample { overview = .sample; return }
        #endif
        do {
            overview = try await model.fleet.shareOverview(key)
        } catch {
            problem = error.localizedDescription
        }
    }

    private func loadPreview() async {
        #if DEBUG
        if key == .sample { preview = .sample(choice); return }
        #endif
        previewing = true
        // Waits for the picks to settle before asking the computer.
        try? await Task.sleep(for: .milliseconds(150))
        if Task.isCancelled { return }
        do {
            var asked = choice
            asked.cardToken = nil
            let answer = try await model.fleet.sharePreview(key, choice: asked)
            if Task.isCancelled { return }
            preview = answer
            problem = nil
        } catch {
            if Task.isCancelled { return }
            preview = nil
            problem = error.localizedDescription
        }
        previewing = false
    }

    private func create() {
        creating = true
        copied = false
        var asked = choice
        asked.cardToken = choice.card == .none ? nil : preview?.card?.token
        Task {
            do {
                created = try await model.fleet.createShare(key, choice: asked)
                problem = nil
                await loadOverview()
            } catch {
                problem = error.localizedDescription
            }
            creating = false
        }
    }

    private func stop(_ share: SessionShare.Summary) {
        stopping.insert(share.share)
        Task {
            do {
                try await model.fleet.stopShare(share.share, on: key.device)
                if created?.share.share == share.share { created = nil }
                await loadOverview()
            } catch {
                problem = error.localizedDescription
            }
            stopping.remove(share.share)
        }
    }

    // MARK: Names

    static func lifetimeName(_ seconds: Int) -> String {
        seconds < 3600 ? "\(seconds / 60) min" : (seconds == 3600 ? "1 hour" : "\(seconds / 3600) hours")
    }

    static func roleName(_ role: SessionShare.PreviewEntry.Role) -> String {
        switch role {
        case .user: "You"
        case .agent: "Agent"
        case .tool: "Tool"
        }
    }

    static func describe(_ share: SessionShare.Summary) -> String {
        let history = share.history == .all ? "Entire conversation" : "From this point"
        let tools = share.includeTools ? "Tool text" : "No tool text"
        return "\(history) · \(tools)"
    }
}

#if DEBUG
private extension SessionShare.Overview {
    /// One share three people are reading, for the sample chat.
    static var sample: Self {
        let now = UInt64(Date().timeIntervalSince1970 * 1000)
        return Self(relay: "https://relay.sheprd.org", active: [
            SessionShare.Summary(share: UUID(), pane: "sample", history: .fromNow, includeTools: false,
                                 createdMs: now - 600_000, expiresMs: now + 3_000_000,
                                 relay: "https://relay.sheprd.org", card: .none, viewers: 3),
        ])
    }
}

private extension SessionShare.Preview {
    static func sample(_ choice: SessionShare.Choice) -> Self? {
        let json = choice.history == .fromNow
            ? #"{"entries": [], "truncated": false, "total_entries": 0}"#
            : #"{"entries": [{"role": "user", "text": "Fix the flaky login test"}, {"role": "agent", "text": "The test races the session cookie. I made it wait for the redirect, and it passes 50 runs in a row."}], "truncated": false, "total_entries": 2}"#
        return try? JSONDecoder().decode(Self.self, from: Data(json.utf8))
    }
}
#endif
