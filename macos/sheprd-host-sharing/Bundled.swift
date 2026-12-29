import Foundation

/// Programs this app runs, which came with it.
enum Bundled {
    /// The broker inside this app, as built on its own, or else the one of the
    /// Sheprd.app whose Contents/Helpers holds it: never one found elsewhere.
    static func broker(for app: URL) -> URL? {
        let name = "Contents/MacOS/sheprd-machine-broker"
        var places = [app.appendingPathComponent(name)]
        let helpers = app.deletingLastPathComponent()
        let contents = helpers.deletingLastPathComponent()
        if helpers.lastPathComponent == "Helpers", contents.lastPathComponent == "Contents" {
            places.append(contents.deletingLastPathComponent().appendingPathComponent(name))
        }
        return places.first { FileManager.default.isExecutableFile(atPath: $0.path) }
    }
}
