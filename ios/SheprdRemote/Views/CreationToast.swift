import SheprdRemoteCore
import SwiftUI

/// New workspaces being made in the background, one capsule each above
/// the tab bar: what the computer is doing and for how long, then Open
/// when it is made while the person was elsewhere, or why it failed with
/// Retry. Shown with the connection toast, and kept away from screens with
/// their own input at the bottom, as it is.
struct CreationToast: View {
    @Environment(AppModel.self) private var model

    var body: some View {
        VStack(spacing: 0) {
            ForEach(model.creations) { item in
                CreationCapsule(item: item)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(.spring(duration: 0.35), value: model.creations)
    }
}

private struct CreationCapsule: View {
    @Environment(AppModel.self) private var model
    let item: PendingCreation

    var body: some View {
        HStack(spacing: 10) {
            switch item.outcome {
            case nil:
                ProgressView().controlSize(.small)
                lines(item.name, detail: {
                    TimelineView(.periodic(from: item.started, by: 1)) { context in
                        Text("\(step) · \(Int(max(0, context.date.timeIntervalSince(item.started)))) s")
                            .monospacedDigit()
                    }
                })
            case .ready:
                Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                lines(item.name, detail: { Text("Ready") })
                Spacer(minLength: 8)
                Button("Open") { model.act(on: item.id) }
                    .buttonStyle(.glass).controlSize(.small)
            case let .failed(error):
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                lines("\(item.name) was not created", detail: { Text(error) })
                Spacer(minLength: 8)
                Button("Retry") { model.act(on: item.id) }
                    .buttonStyle(.glass).controlSize(.small)
            }
        }
        .padding(.horizontal, 16).padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .glassEffect(.regular, in: .capsule)
        // A tap closes one that ended; one still running keeps going
        // whether shown or not, so it stays.
        .contentShape(.capsule)
        .onTapGesture { if item.outcome != nil { model.dismissCreation(item.id) } }
        .accessibilityElement(children: .combine)
        .accessibilityAction(named: "Close") { model.dismissCreation(item.id) }
        .padding(.horizontal, 16).padding(.bottom, 8)
    }

    private func lines(_ title: String, @ViewBuilder detail: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title).font(.subheadline.weight(.medium)).lineLimit(1).truncationMode(.middle)
            detail().font(.caption).foregroundStyle(.secondary).lineLimit(2)
        }
    }

    /// The step, as the computer last said.
    private var step: String {
        if item.waiting { return "Waiting for the computer" }
        return switch item.step {
        case .fetching: "Fetching the pull request"
        case .checkingOut: "Git is checking out files"
        case .opening: "Opening the workspace"
        case .startingChat: "Starting the chat"
        case .done, .failed, .working: "Creating the workspace"
        }
    }
}
