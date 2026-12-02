import SheprdGitHub
import SwiftUI

/// Merging an open pull request the reading account may write to: where
/// it stands, and a button that asks which of the repository's methods
/// to merge with before it does.
struct PullRequestMergeSection: View {
    let detail: PullRequestDetail
    let merging: Bool
    let error: String?
    let onMerge: (PullRequestMergeMethod) -> Void
    @State private var confirming = false

    private var blocker: PullRequestDetail.MergeBlocker? { detail.mergeBlocker }
    private var methods: [PullRequestMergeMethod] { detail.merge?.methods ?? [] }

    var body: some View {
        Section {
            VStack(alignment: .leading, spacing: 12) {
                status
                Button {
                    confirming = true
                } label: {
                    HStack(spacing: 8) {
                        if merging {
                            ProgressView().tint(.white)
                        } else {
                            Image(systemName: "arrow.triangle.merge")
                        }
                        Text(merging ? "Merging…" : "Merge pull request")
                    }
                    .font(.body.weight(.semibold))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 4)
                }
                .buttonStyle(.glassProminent)
                .tint(.green)
                .disabled(blocker != nil || merging)
                if let error {
                    Label(error, systemImage: "exclamationmark.triangle.fill")
                        .font(.footnote).foregroundStyle(.red)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(.vertical, 4)
            #if DEBUG
            // `-githubDemo detail-merge` asks how to merge, for the simulator loop.
            .onAppear { if PullRequestDemo.opensMerge { confirming = true } }
            #endif
            .confirmationDialog(confirmTitle, isPresented: $confirming, titleVisibility: .visible) {
                ForEach(methods) { method in
                    Button(method.title) { onMerge(method) }
                }
                Button("Cancel", role: .cancel) {}
            }
        }
    }

    private var confirmTitle: String {
        detail.baseRef.isEmpty ? "Merge #\(detail.number)?" : "Merge #\(detail.number) into \(detail.baseRef)?"
    }

    @ViewBuilder private var status: some View {
        let (symbol, color, text) = statusLine
        Label {
            Text(text).font(.subheadline).fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image(systemName: symbol).foregroundStyle(color)
        }
    }

    private var statusLine: (String, Color, String) {
        if let blocker {
            let symbol = blocker == .checking || blocker == .queued ? "clock" : "exclamationmark.triangle.fill"
            return (symbol, blocker == .conflicts ? .red : .orange, blocker.reason)
        }
        if detail.merge?.state == .unstable {
            return ("checkmark.circle.fill", .orange, "Some checks did not pass, but none are required.")
        }
        return ("checkmark.circle.fill", .green, "Ready to merge.")
    }
}
