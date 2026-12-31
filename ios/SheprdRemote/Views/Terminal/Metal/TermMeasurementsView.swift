import Metal
import SheprdRemoteCore
import SheprdTerminal
import SwiftUI
import UIKit

/// Settings › Labs › Measurements: records the numbers the terminal spike
/// decides on (docs/ios-terminal-ghostty-spike.md, Measurements) and shows
/// them as one text to copy.
struct TermMeasurementsView: View {
    @Environment(AppModel.self) private var model
    @State private var recording = TermRecorder.shared.isRecording
    @State private var testing = false
    @State private var copied = false

    var body: some View {
        List {
            Section {
                Toggle("Record Terminals", isOn: $recording)
                Button {
                    testing = true
                    Task {
                        await TermMemoryTest.run(fleet: model.fleet)
                        testing = false
                    }
                } label: {
                    LabeledContent("Test Memory") { if testing { ProgressView() } }
                }
                .disabled(!recording || testing)
            } footer: {
                Text("While on, every terminal you open is timed until you turn this off or quit Sheprd. Only counts and times are kept, never what a terminal shows or what you type. Test Memory counts the bytes in loaded chat text and images, then fills 1 and 5 terminals with 10,000 lines each.")
            }
            if recording || TermRecorder.shared.summary != nil {
                Section("Summary") {
                    // Read again every second while it grows.
                    TimelineView(.periodic(from: .now, by: 1)) { _ in
                        Text(verbatim: TermRecorder.shared.summary ?? "")
                            .font(.caption.monospaced())
                            .textSelection(.enabled)
                    }
                    Button(copied ? "Copied" : "Copy Summary", systemImage: copied ? "checkmark" : "doc.on.doc") {
                        UIPasteboard.general.string = TermRecorder.shared.summary
                        copied = true
                    }
                }
            }
        }
        .navigationTitle("Measurements")
        .navigationBarTitleDisplayMode(.inline)
        .onChange(of: recording) { _, on in TermRecorder.shared.record(on) }
        .task(id: copied) {
            guard copied else { return }
            try? await Task.sleep(for: .seconds(2))
            copied = false
        }
    }
}

/// What a pane costs with its scrollback full: an emulator holding 10,000
/// lines and the renderer that drew them, without the window's own buffers.
@MainActor
enum TermMemoryTest {
    nonisolated static let lines = 10_000

    static func run(fleet: Fleet) async {
        await measureChats(fleet)
        // Prepare the input once, outside both measured allocations.
        let flood = await Task.detached { TermRecording.flood(lines: lines, columns: 60) }.value
        for count in [1, 5] {
            guard let before = TermRecorder.footprint else { return }
            var panes: [(TermEmulator, TermRenderer)] = []
            for _ in 0..<count {
                guard let pane = await pane(flood) else { return }
                panes.append(pane)
            }
            guard let after = TermRecorder.footprint else { return }
            let each = max(0, after - before) / count
            withExtendedLifetime(panes) { TermRecorder.shared.panes(count, each: each) }
        }
    }

    private static func measureChats(_ fleet: Fleet) async {
        let entries = fleet.chats.values.map { [$0.transcript?.entries ?? [], $0.history.entries, $0.history.olderPrompts] }
        let sizes = await Task.detached(priority: .utility) { payload(entries.joined().joined()) }.value
        TermRecorder.shared.chatPayload(count: entries.count, text: sizes.text, images: sizes.images)
    }

    /// Count the large fields without serializing another copy of the chats.
    nonisolated static func payload(_ entries: some Sequence<Entry>) -> (text: Int, images: Int) {
        var text = 0, images = 0
        for entry in entries {
            switch entry.kind {
            case let .user(value, _), let .agent(value), let .thought(value):
                text += value.utf8.count
            case let .notice(notice):
                text += notice.text.utf8.count + (notice.details?.utf8.count ?? 0)
                for reply in notice.answers {
                    text += reply.question.utf8.count + reply.answer.utf8.count
                }
            case let .turn(summary):
                text += summary.patch?.utf8.count ?? 0
            case let .image(_, image, caption):
                text += caption?.utf8.count ?? 0
                images += image.data.utf8.count
            case let .tool(tool):
                for item in tool.content {
                    switch item {
                    case let .text(value): text += value.utf8.count
                    case let .diff(_, old, new): text += (old?.utf8.count ?? 0) + new.utf8.count
                    case let .image(image): images += image.data.utf8.count
                    case .terminal: break
                    }
                }
            }
        }
        return (text, images)
    }

    private static func pane(_ flood: TermRecording) async -> (TermEmulator, TermRenderer)? {
        guard let emulator = try? TermEmulator(columns: 60, rows: 40),
              let renderer = TermRenderer(metrics: TermCellMetrics(fontSize: 12, scale: 3))
        else { return nil }
        await emulator.consume(flood.events(speed: 0))
        if let frame = emulator.frame(force: true) {
            var scene = TermScene()
            scene.rows = (0..<frame.rows).map { frame.changed[$0] ?? TermGridRow(cells: []) }
            renderer.build(scene)
        }
        return (emulator, renderer)
    }
}
