#if DEBUG
import SheprdRemoteCore
import SwiftUI
import UIKit

/// The lines of managed agents under their caller, in each state they can
/// be in, as Home's cells draw them (`HomeRowContent.workers`).
struct CatalogWorkers: View {
    private var rows: [HomeRowContent] {
        guard var caller = CatalogSamples.standings.first(where: { $0.chat.pane == "asking" }) else { return [] }
        caller.workers = CatalogSamples.standings.filter { ["working", "stuck", "background", "finished", "idle"].contains($0.chat.pane) }
        return [true, false].flatMap { expanded in
            HomeRowContent.workers(of: caller, expanded: expanded, pullRequest: { _ in nil }, now: .now, offline: false)
        }
    }

    var body: some View {
        CatalogSection(title: "Managed agents", note: "Connected status icons and a single time for the latest report, expanded and collapsed.") {
            VStack(spacing: 0) {
                ForEach(Array(rows.enumerated()), id: \.offset) { _, content in WorkerLine(content: content) }
            }
        }
    }
}

private struct WorkerLine: UIViewRepresentable {
    let content: HomeRowContent

    private func style(_ traits: UITraitCollection) -> HomeRowStyle {
        HomeRowStyle(traits: traits, titleLines: RowLines.titleDefault, detailLines: RowLines.detailDefault)
    }

    func makeUIView(context: Context) -> HomeRowCell { HomeRowCell(style: .default, reuseIdentifier: nil) }

    func updateUIView(_ cell: HomeRowCell, context: Context) {
        cell.backgroundConfiguration = .clear()
        cell.show(content, style: style(cell.traitCollection), last: true, now: .now)
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: HomeRowCell, context: Context) -> CGSize? {
        guard let width = proposal.width, width.isFinite else { return nil }
        let layout = content.layout(style(uiView.traitCollection), width: width, leading: RowGeometry.inset, trailing: RowGeometry.inset)
        return CGSize(width: width, height: layout.height)
    }
}
#endif
