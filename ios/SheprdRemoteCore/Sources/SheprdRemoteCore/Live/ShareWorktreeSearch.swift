import Foundation

/// Multi-token search matcher for choosing an existing worktree in the Share
/// Sheet. Matches worktree name, Git branch, repository name, checkout path,
/// labels, and PR numbers (e.g. `2048`, `#2048`, `pr#2048`, `pr 2048`).
public enum ShareWorktreeSearch {
    public static func matches(
        query: String,
        label: String,
        branch: String?,
        repoLabel: String?,
        cwd: String,
        labels: [String] = [],
        prNumber: UInt64? = nil
    ) -> Bool {
        let tokens = query
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
            .split(whereSeparator: \.isWhitespace)
            .map(String.init)
        guard !tokens.isEmpty else { return true }

        var haystack: [String] = [
            label.lowercased(),
            cwd.lowercased(),
        ]
        if let branch, !branch.isEmpty {
            haystack.append(branch.lowercased())
        }
        if let repoLabel, !repoLabel.isEmpty {
            haystack.append(repoLabel.lowercased())
        }
        for tag in labels where !tag.isEmpty {
            haystack.append(tag.lowercased())
        }
        if let prNumber {
            let digits = String(prNumber)
            haystack.append(digits)
            haystack.append("#\(digits)")
            haystack.append("pr\(digits)")
            haystack.append("pr#\(digits)")
            haystack.append("pr")
        }

        return tokens.allSatisfy { token in
            haystack.contains { $0.contains(token) }
        }
    }
}
