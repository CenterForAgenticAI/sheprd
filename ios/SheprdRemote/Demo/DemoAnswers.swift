import SheprdRemoteCore

/// Calls the demo's computers answer from `DemoData`, as Android's demo
/// does, so the forms and the changes screen show what a computer would
/// send. Every other call to them still fails with `FleetError.demo`.
extension Fleet {
    /// The agents and folders a new tab, chat, or workspace offers.
    func newOptions(_ device: String) async throws -> NewOptions {
        if DemoFleet.owns(device), let options = DemoData.newOptions { return options }
        return try await call(device) { client, token in try await client.newOptions(bearer: token) }
    }

    /// What a new worktree of the folder `cwd` may start from.
    func newSources(_ device: String, cwd: String) async throws -> NewSources? {
        if DemoFleet.owns(device) { return DemoData.newSources }
        return try await call(device) { client, token in try await client.newSources(cwd: cwd, bearer: token) }
    }

    /// The files `workspace` changes.
    func changes(_ device: String, workspace: String, scope: ChangeScope) async throws -> ChangeList {
        if DemoFleet.owns(device) { return DemoData.changes }
        return try await call(device) { client, token in try await client.changes(workspace: workspace, scope: scope, bearer: token) }
    }

    /// One changed file's lines.
    func fileDiff(_ device: String, path: String, workspace: String, scope: ChangeScope) async throws -> FileDiff {
        if DemoFleet.owns(device) { return DemoData.fileDiff(path: path) }
        return try await call(device) { client, token in try await client.fileDiff(path, workspace: workspace, scope: scope, bearer: token) }
    }
}
