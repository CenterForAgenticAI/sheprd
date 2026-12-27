import Foundation
import SheprdRemoteCore

extension RemoteClient {
    /// A page of what this computer's chats sent and received, and those of
    /// the computers it reads. An older computer answers 404.
    func library(_ query: LibraryQuery, after place: LibraryPlace?, limit: Int, bearer: String) async throws -> LibraryListing {
        let items = Self.query(query.parameters(after: place, limit: limit))
        return try await send("GET", "/api/v2/library?\(items)", bearer: bearer, timeout: 15)
    }

    func chatVideo(_ request: ChatVideoRequest, bearer: String) async throws -> LibrarySentItem {
        try await send("POST", "/api/v2/library/video", body: request, bearer: bearer, timeout: 15)
    }

    /// An item's JPEG preview.
    func libraryPreview(_ id: String, bearer: String) async throws -> Data {
        let request = try libraryRequest(id, "thumb", bearer: bearer, timeout: 20)
        let (data, response) = try await session.data(for: Self.tagged(request))
        guard let http = response as? HTTPURLResponse else { throw RemoteError.notHTTP }
        guard http.statusCode == 200 else {
            throw RemoteError.status(http.statusCode, Refusal.text(status: http.statusCode, body: data))
        }
        return data
    }

    /// Downloads an item's copy to disk; the caller owns the file.
    func libraryFile(_ id: String, bearer: String) async throws -> URL {
        let request = try libraryRequest(id, "file", bearer: bearer, timeout: 60)
        let (temporary, response) = try await session.download(for: Self.tagged(request))
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        guard status == 200 else {
            try? FileManager.default.removeItem(at: temporary)
            throw RemoteError.status(status, "The computer couldn’t send this file (HTTP \(status)).")
        }
        return temporary
    }

    /// A video's size, when this computer sends parts of files. `nil` from
    /// one too old to, without taking the whole file from it.
    func videoSize(_ file: VideoFile, bearer: String) async throws -> Int64? {
        let (bytes, response) = try await session.bytes(for: Self.tagged(videoRequest(file, 0..<2, bearer: bearer)))
        bytes.task.cancel()
        if (response as? HTTPURLResponse)?.statusCode == 200 { return nil }
        return try Self.part(response).total
    }

    /// The bytes `range` of a video of `size` bytes.
    func videoPart(_ file: VideoFile, _ range: Range<Int64>, of size: Int64, bearer: String) async throws -> Data {
        let (data, response) = try await session.data(for: Self.tagged(videoRequest(file, range, bearer: bearer)))
        let part = try Self.part(response)
        guard part.total == size else { throw RemoteError.status(410, "This video changed on the computer.") }
        guard part.start == range.lowerBound, part.last == range.upperBound - 1, data.count == range.count else {
            throw URLError(.networkConnectionLost)
        }
        return data
    }

    private func videoRequest(_ file: VideoFile, _ range: Range<Int64>, bearer: String) throws -> URLRequest {
        let path = switch file {
        case let .library(id): "/api/v2/library/\(Self.segment(id))/file"
        case let .shared(link): "/api/v2/files/\(link.id)"
        }
        guard let url = URL(string: origin + path) else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.timeoutInterval = 30
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        request.setValue(ByteRange.header(range), forHTTPHeaderField: "Range")
        return request
    }

    private static func part(_ response: URLResponse) throws -> ByteRange {
        guard let http = response as? HTTPURLResponse else { throw RemoteError.notHTTP }
        guard http.statusCode == 206 else {
            throw RemoteError.status(http.statusCode, http.statusCode == 404 || http.statusCode == 410
                ? "This video is no longer on the computer."
                : "The computer couldn’t send this video (HTTP \(http.statusCode)).")
        }
        guard let part = http.value(forHTTPHeaderField: "Content-Range").flatMap(ByteRange.init(contentRange:)) else {
            throw RemoteError.notHTTP
        }
        return part
    }

    /// Removes this computer's copies of what was sent before a time, or
    /// only says what that would remove.
    func purgeLibrary(_ purge: LibraryPurgeRequest, bearer: String) async throws -> LibraryPurged {
        try await send("POST", "/api/v2/library/purge", body: purge, bearer: bearer, timeout: 60)
    }

    private func libraryRequest(_ id: String, _ part: String, bearer: String, timeout: TimeInterval) throws -> URLRequest {
        guard let url = URL(string: origin + "/api/v2/library/\(Self.segment(id))/\(part)") else { throw RemoteError.unreachable }
        var request = URLRequest(url: url)
        request.timeoutInterval = timeout
        request.setValue("Bearer \(bearer)", forHTTPHeaderField: "Authorization")
        return request
    }
}

/// Where a computer keeps a video the phone plays.
enum VideoFile: Hashable, Sendable {
    case library(String)
    case shared(SharedFileLink)
}
