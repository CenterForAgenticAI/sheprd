import MoonKit
import MoonUI
import SheprdRemoteCore
import SwiftUI

/// A Luau component an agent shows in a chat: its own view, or its source
/// when the person asks for that. A card frames itself; anything else gets a
/// frame that says what it is.
struct ChatComponentCard: View {
    let component: ChatComponent
    @Environment(\.openURL) private var openURL

    var body: some View {
        Group {
            if component.showsCode {
                VStack(alignment: .trailing, spacing: 0) {
                    CodeBlock(language: ComponentFence.language, text: component.source)
                    toggle("Run component", "play")
                }
            } else if framesItself {
                VStack(alignment: .trailing, spacing: 0) {
                    content
                    toggle("Show code", "chevron.left.forwardslash.chevron.right")
                }
            } else {
                VStack(alignment: .leading, spacing: Tokens.Space.s) {
                    HStack {
                        Label("Component", systemImage: "puzzlepiece.extension")
                            .font(.footnote).foregroundStyle(.secondary)
                        Spacer(minLength: 0)
                        toggle("Show code", "chevron.left.forwardslash.chevron.right")
                    }
                    content.padding(.bottom, Tokens.Space.l)
                }
                .padding(.leading, Tokens.Space.l)
                .padding(.trailing, Tokens.Space.s)
                .background(.fill.quaternary, in: .rect(cornerRadius: Tokens.Radius.sm))
            }
        }
        .onAppear { component.open = { openURL($0) } }
    }

    private var framesItself: Bool {
        guard component.problem == nil, case let .running(workspace) = component.state else { return false }
        return workspace.drawing(of: Workspace.shell).tree?.kind == .card
    }

    @ViewBuilder
    private var content: some View {
        switch component.state {
        case .starting:
            note("Starting…")
        case .paused:
            again { note("Paused to make room for others.") }
        case let .running(workspace):
            if let problem = component.problem {
                again {
                    Text("The component stopped: \(String(problem.prefix(600)))")
                        .font(.footnote).foregroundStyle(Tokens.ToneInk.attention)
                        .textSelection(.enabled)
                }
            } else if workspace.drawing(of: Workspace.shell).tree == nil {
                note("Starting…")
            } else {
                MoonInline().environment(workspace)
            }
        }
    }

    private func note(_ text: LocalizedStringKey) -> some View {
        Text(text).font(.footnote).foregroundStyle(.secondary)
    }

    private func again(@ViewBuilder _ reason: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: Tokens.Space.m) {
            reason().frame(maxWidth: .infinity, alignment: .leading)
            Button("Run Again") { component.restart() }.buttonStyle(.bordered)
        }
    }

    private func toggle(_ title: LocalizedStringKey, _ symbol: String) -> some View {
        HStack(spacing: Tokens.Space.s) {
            if case let .running(workspace) = component.state { LateSpinner(busy: workspace.isAnswering) }
            toggleButton(title, symbol)
        }
    }

    private func toggleButton(_ title: LocalizedStringKey, _ symbol: String) -> some View {
        Button { component.showsCode.toggle() } label: {
            Label(title, systemImage: symbol)
                .font(.caption).foregroundStyle(.secondary)
                .frame(minHeight: 44)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

/// Shows that a component's answer is late; most come within a frame.
private struct LateSpinner: View {
    let busy: Bool
    @State private var late = false

    var body: some View {
        Group {
            if late { ProgressView().controlSize(.small).accessibilityLabel("Working") }
        }
        .task(id: busy) {
            late = false
            guard busy, (try? await Task.sleep(for: .milliseconds(150))) != nil else { return }
            late = true
        }
    }
}
