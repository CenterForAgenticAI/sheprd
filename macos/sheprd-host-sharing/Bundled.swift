import Foundation

/// What belongs to this build of the app: the programs it came with and its keys.
enum Bundled {
    /// Where permanent keys are kept. A development build has an ID of its own,
    /// so revoking a key in it leaves the installed app's keys alone.
    static func keys(for identifier: String?) -> URL {
        URL.applicationSupportDirectory.appendingPathComponent(identifier ?? "so.pen.sheprd.host-sharing")
    }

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

    /// Which file a program is. An update of Sheprd puts another at the same
    /// path while this app still runs the code it was opened with.
    struct Stamp: Equatable {
        let file: Int
        let modified: Date
    }

    static func stamp(of program: URL?) -> Stamp? {
        guard let program,
              let found = try? FileManager.default.attributesOfItem(atPath: program.path),
              let file = found[.systemFileNumber] as? Int, let modified = found[.modificationDate] as? Date
        else { return nil }
        return Stamp(file: file, modified: modified)
    }
}
