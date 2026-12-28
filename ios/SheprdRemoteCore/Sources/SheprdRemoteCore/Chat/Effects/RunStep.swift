import Foundation

/// A suggestion that runs a command instead of prompting the agent, its
/// label and then the command as a shell shows it, in backticks:
/// `Merge PR #830 \`$ gh pr merge 830 --merge\``. Mirrors the computer's
/// `sheprd_chat_protocol::run_step`, which checks the command again.
struct RunStep: Equatable {
    /// What the button says.
    let label: String
    /// The command, as `sh -c` takes it.
    let line: String

    /// `text`, a suggestion, when it runs a command.
    init?(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasSuffix("`"), let mark = trimmed.range(of: " `$ ") else { return nil }
        let rest = trimmed[mark.upperBound...]
        guard !rest.isEmpty else { return nil }
        label = trimmed[..<mark.lowerBound].trimmingCharacters(in: .whitespaces)
        line = rest.dropLast().trimmingCharacters(in: .whitespaces)
        guard !label.isEmpty, !line.isEmpty, !line.contains("`") else { return nil }
        let hidden: Set<Unicode.GeneralCategory> = [.control, .format, .lineSeparator, .paragraphSeparator]
        guard !line.unicodeScalars.contains(where: { hidden.contains($0.properties.generalCategory) }) else { return nil }
    }

    /// `label` and `line` as a suggestion's text, or `nil` when they do not
    /// make one short enough to offer.
    static func text(label: String, line: String) -> String? {
        let text = "\(label) `$ \(line)`"
        return text.unicodeScalars.count <= NextDirective.maxLength && RunStep(text) != nil ? text : nil
    }

    /// The pull request `label` says to merge and nothing more, such as
    /// `Merge PR #830` or `Merge #830`.
    static func merges(_ label: String) -> Int? {
        guard let match = label.trimmingCharacters(in: .whitespaces).lowercased()
            .wholeMatch(of: /merge +(?:the )?(?:pull request |pr )?#([0-9]+)/) else { return nil }
        return Int(match.1)
    }
}
