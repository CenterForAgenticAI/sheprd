import SheprdRemoteCore
import SwiftUI

/// What a search that found nothing shows: an agent to ask, while a
/// computer is connected to run it.
struct AskAgentEmpty: View {
    @Environment(AppModel.self) private var model
    let query: String

    var body: some View {
        let offered = model.canAskAgent(toFind: query)
        let problem = model.askAgentProblem(query)
        if offered || problem != nil {
            EmptyState(
                symbol: "magnifyingglass", title: "No Results for “\(query)”",
                message: problem ?? "Nothing matched. An agent can look through your chats, spaces, and pull requests for it.",
                primary: offered ? SurfaceAction(label: model.askingAgent ? "Starting…" : "Ask an Agent") {
                    model.askAgent(toFind: query)
                } : nil
            )
            .disabled(model.askingAgent)
        } else {
            ContentUnavailableView.search(text: query)
        }
    }
}

/// The same offer under results that hold no agent or workspace.
struct AskAgentRow: View {
    @Environment(AppModel.self) private var model
    let query: String

    var body: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.xs) {
            Button(model.askingAgent ? "Starting…" : "Ask an Agent", systemImage: "sparkles") { model.askAgent(toFind: query) }
                .buttonKind(.quiet)
                .disabled(model.askingAgent)
            if let problem = model.askAgentProblem(query) {
                Text(problem).font(.footnote).foregroundStyle(.red)
            }
        }
        .frame(maxWidth: .infinity, minHeight: Tokens.Size.tapTargetIOS, alignment: .leading)
    }
}
