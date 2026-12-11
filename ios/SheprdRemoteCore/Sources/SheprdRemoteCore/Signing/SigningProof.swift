import CryptoKit
import Foundation

/// A file a commit changes, against its first parent.
public struct SignedChange: Hashable, Sendable, Identifiable {
    public enum Mark: String, Hashable, Sendable {
        case added = "A", modified = "M", deleted = "D"
    }

    public var mark: Mark
    public var path: String
    public var id: String { path }

    public var name: String { path.split(separator: "/").last.map(String.init) ?? path }
    public var folder: String { path.split(separator: "/").dropLast().joined(separator: "/") }
}

/// The files a commit changes, worked out on this device from Git's own
/// objects. A commit names its tree and parent by hash and a tree names
/// each file by hash, so a computer cannot leave a file out or add one:
/// what does not hash to the id that names it is not found, and then there
/// is no list at all.
public enum SigningProof {
    private struct Entry: Equatable {
        var mode: String
        var id: String
        var isFolder: Bool { mode == "40000" }
    }

    /// What one check may cost. Folders are sent once but may be named many
    /// times, so a small request could otherwise list files without end.
    private struct Budget {
        static let depth = 100
        /// What each changed entry costs besides its path.
        static let entry = 100
        /// Bytes of folders read and of paths made: room for some 50,000
        /// changed files.
        var left = 8 * 1024 * 1024

        mutating func spend(_ count: Int) -> Bool {
            left -= count
            return left >= 0
        }
    }

    /// `nil` when the objects sent do not prove every change, or would take
    /// too long to.
    public static func changes(of object: SigningObject, proof: [SigningRequest.GitObject]) -> [SignedChange]? {
        guard case let .commit(tree, parents) = object.kind else { return nil }
        var trees: [String: Data] = [:]
        var commits: [String: Data] = [:]
        for item in proof {
            guard let data = Data(base64Encoded: item.data) else { return nil }
            let id = id(kind: item.kind, data, like: tree)
            if item.kind == "tree" { trees[id] = data } else if item.kind == "commit" { commits[id] = data }
        }
        var before: String?
        if let parent = parents.first {
            guard let commit = commits[parent],
                  let line = String(decoding: commit, as: UTF8.self).split(separator: "\n").first,
                  line.hasPrefix("tree ") else { return nil }
            before = String(line.dropFirst(5))
        }
        var changes: [SignedChange] = []
        var budget = Budget()
        guard walk(before, tree, path: "", depth: 0, trees: trees, budget: &budget, into: &changes) else { return nil }
        return changes.sorted { $0.path < $1.path }
    }

    private static func walk(
        _ old: String?, _ new: String?, path: String, depth: Int, trees: [String: Data],
        budget: inout Budget, into changes: inout [SignedChange]
    ) -> Bool {
        guard old != new else { return true }
        let size = [old, new].compactMap { $0.flatMap { trees[$0]?.count } }.reduce(0, +)
        guard depth < Budget.depth, budget.spend(size) else { return false }
        guard let before = entries(old, trees), let after = entries(new, trees) else { return false }
        for name in Set(before.keys).union(after.keys) {
            let (was, now) = (before[name], after[name])
            guard was != now else { continue }
            guard budget.spend(Budget.entry + path.utf8.count + name.utf8.count) else { return false }
            let full = path.isEmpty ? name : "\(path)/\(name)"
            let folders = (was.flatMap { $0.isFolder ? $0.id : nil }, now.flatMap { $0.isFolder ? $0.id : nil })
            if folders.0 != nil || folders.1 != nil,
               !walk(folders.0, folders.1, path: full, depth: depth + 1, trees: trees, budget: &budget, into: &changes) { return false }
            switch (was.flatMap { $0.isFolder ? nil : $0 }, now.flatMap { $0.isFolder ? nil : $0 }) {
            case (nil, nil): break
            case (nil, _): changes.append(SignedChange(mark: .added, path: full))
            case (_, nil): changes.append(SignedChange(mark: .deleted, path: full))
            default: changes.append(SignedChange(mark: .modified, path: full))
            }
        }
        return true
    }

    private static func entries(_ id: String?, _ trees: [String: Data]) -> [String: Entry]? {
        guard let id else { return [:] }
        guard let tree = trees[id] else { return nil }
        let width = id.utf8.count / 2
        var entries: [String: Entry] = [:]
        var rest = tree[...]
        while !rest.isEmpty {
            guard let space = rest.firstIndex(of: 0x20), let end = rest[space...].firstIndex(of: 0) else { return nil }
            let bytes = rest[rest.index(after: end)...]
            guard bytes.count >= width else { return nil }
            let name = SigningObject.visible(String(decoding: rest[rest.index(after: space)..<end], as: UTF8.self))
            let entry = Entry(mode: String(decoding: rest[..<space], as: UTF8.self), id: Data(bytes.prefix(width)).hexString)
            // Two names that show alike would hide one of them.
            guard entries.updateValue(entry, forKey: name) == nil else { return nil }
            rest = bytes.dropFirst(width)
        }
        return entries
    }

    /// The SHA-1 id of a tree or commit with this content.
    public static func objectID(_ kind: String, _ data: Data) -> String { id(kind: kind, data, like: "") }

    /// Git's id for `data`, with the hash the ids of this repository use.
    private static func id(kind: String, _ data: Data, like id: String) -> String {
        let whole = Data("\(kind) \(data.count)\0".utf8) + data
        return id.utf8.count == 64
            ? Data(SHA256.hash(data: whole)).hexString
            : Data(Insecure.SHA1.hash(data: whole)).hexString
    }
}
