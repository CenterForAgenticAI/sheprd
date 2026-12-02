import SwiftUI

/// Which segment the GitHub tab shows: Pull Requests or Issues.
enum GitHubTabSection: String, CaseIterable, Hashable, Identifiable {
    case pullRequests
    case issues

    static let key = "githubTabSection"

    var id: Self { self }

    var title: String {
        switch self {
        case .pullRequests: "PRs"
        case .issues: "Issues"
        }
    }
}

/// The GitHub tab: switches between Pull Requests and Issues via a segmented
/// control centered in the navigation bar, drawing with either SwiftUI or Luau.
struct GitHubTab: View {
    var engine: ScreenEngine = .swift
    @AppStorage(GitHubTabSection.key) private var section = GitHubTabSection.pullRequests

    var body: some View {
        Group {
            switch (engine, section) {
            case (.swift, .pullRequests):
                PullRequestsList(section: $section)
            case (.swift, .issues):
                IssuesList(section: $section)
            case (.luau, .pullRequests):
                LuauPullRequestsList(section: $section)
            case (.luau, .issues):
                LuauIssuesList(section: $section)
            }
        }
        #if DEBUG
        .task {
            switch UserDefaults.standard.string(forKey: "githubSection") {
            case "issues": section = .issues
            case "prs", "pullRequests": section = .pullRequests
            default: break
            }
        }
        #endif
    }
}

/// The segmented control in the GitHub tab's navigation bar.
struct GitHubSectionPicker: View {
    @Binding var selection: GitHubTabSection

    var body: some View {
        Picker("GitHub", selection: $selection) {
            ForEach(GitHubTabSection.allCases) { item in
                Text(item.title).tag(item)
            }
        }
        .pickerStyle(.segmented)
        .frame(width: 156)
        .accessibilityLabel("GitHub section")
    }
}
