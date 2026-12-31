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
                    guard let task = TermMemoryTest.start(fleet: model.fleet) else { return }
                    testing = true
                    Task {
                        await task.value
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

    struct Result: Sendable {
        let chats, text, images: Int
        var panes: [(count: Int, each: Int)] = []
    }

    static func start(fleet: Fleet) -> Task<Void, Never>? {
        TermRecorder.shared.startMemoryTest { await run(fleet: fleet) }
    }

    private static func run(fleet: Fleet) async -> Result {
        var result = await measureChats(count: fleet.chats.count, entries: fleet.chats.values.flatMap {
            [$0.transcript?.entries ?? [], $0.history.entries, $0.history.olderPrompts]
        })
        guard !Task.isCancelled else { return result }
        // Prepare the input once, outside both measured allocations.
        let flood = await makeFlood()
        for count in [1, 5] {
            guard !Task.isCancelled, let before = TermRecorder.footprint else { return result }
            var panes: [(TermEmulator, TermRenderer)] = []
            for _ in 0..<count {
                guard let pane = await pane(flood) else { return result }
                panes.append(pane)
            }
            let after = withExtendedLifetime((panes, flood)) { TermRecorder.footprint }
            guard let after else { return result }
            result.panes.append((count, max(0, after - before) / count))
        }
        return result
    }

    @concurrent private static func makeFlood() async -> TermRecording {
        TermRecording.flood(lines: lines, columns: 60)
    }

    @concurrent private static func measureChats(count: Int, entries: [[Entry]]) async -> Result {
        let sizes = payload(entries.joined())
        return Result(chats: count, text: sizes.text, images: sizes.images)
    }

    /// Count the large fields without serializing another copy of the chats.
    nonisolated static func payload(_ entries: some Sequence<Entry>) -> (text: Int, images: Int) {
        var text = 0, images = 0
        for entry in entries {
            if Task.isCancelled { break }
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
        guard !Task.isCancelled else { return nil }
        if let frame = emulator.frame(force: true) {
            var scene = TermScene()
            scene.rows = (0..<frame.rows).map { frame.changed[$0] ?? TermGridRow(cells: []) }
            renderer.build(scene)
        }
        return (emulator, renderer)
    }
}
