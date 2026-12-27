import AVFoundation
import SheprdRemoteCore
import UniformTypeIdentifiers

/// Hands AVFoundation a video that stays on the computer, a part at a time
/// as playing and seeking ask for it. AVFoundation cannot fetch it alone:
/// the computer is trusted only through its own CA, and its address and the
/// token change with the connection.
///
/// `requests` is only touched on `queue`, where AVFoundation calls too.
final class VideoStream: NSObject, AVAssetResourceLoaderDelegate, @unchecked Sendable {
    typealias Fetch = @Sendable (Range<Int64>) async throws -> Data

    let asset: AVURLAsset
    let size: Int64
    private let type: UTType
    private let fetch: Fetch
    private let queue = DispatchQueue(label: "so.pen.herdr.remote.video")
    private var requests: [ObjectIdentifier: Task<Void, Never>] = [:]

    /// The first part is small, so a film starts soon; later ones are
    /// bigger, so a relay's round trips do not hold it up.
    private static let firstPart: Int64 = 128 * 1024
    private static let largestPart: Int64 = 1024 * 1024

    init?(name: String, size: Int64, fetch: @escaping Fetch) {
        let ending = (name as NSString).pathExtension.lowercased()
        // A scheme AVFoundation does not know makes it ask this delegate.
        guard size > 0, let url = URL(string: "sheprd-video://computer/video.\(ending)") else { return nil }
        type = UTType(filenameExtension: ending) ?? .mpeg4Movie
        self.size = size
        self.fetch = fetch
        asset = AVURLAsset(url: url)
        super.init()
        asset.resourceLoader.setDelegate(self, queue: queue)
    }

    deinit { for task in requests.values { task.cancel() } }

    /// Lets the loading request cross into the task that answers it, which
    /// uses it only on `queue`.
    private struct Request: @unchecked Sendable { let loading: AVAssetResourceLoadingRequest }

    func resourceLoader(
        _ resourceLoader: AVAssetResourceLoader,
        shouldWaitForLoadingOfRequestedResource loadingRequest: AVAssetResourceLoadingRequest
    ) -> Bool {
        if let information = loadingRequest.contentInformationRequest {
            information.contentType = type.identifier
            information.contentLength = size
            information.isByteRangeAccessSupported = true
        }
        guard let data = loadingRequest.dataRequest else {
            loadingRequest.finishLoading()
            return true
        }
        let start = data.requestedOffset
        let end = data.requestsAllDataToEndOfResource ? size : min(size, start + Int64(data.requestedLength))
        let request = Request(loading: loadingRequest)
        let (queue, fetch) = (queue, fetch)
        requests[ObjectIdentifier(loadingRequest)] = Task { [weak self] in
            let failure: Error?
            do {
                var at = start
                var part = Self.firstPart
                while at < end {
                    let next = min(end, at + part)
                    let bytes = try await Self.patiently { try await fetch(at..<next) }
                    try Task.checkCancellation()
                    await Self.on(queue) {
                        if !request.loading.isCancelled { request.loading.dataRequest?.respond(with: bytes) }
                    }
                    at = next
                    part = min(part * 2, Self.largestPart)
                }
                failure = nil
            } catch {
                failure = error
            }
            await Self.on(queue) { [weak self] in
                self?.requests[ObjectIdentifier(request.loading)] = nil
                guard !request.loading.isCancelled, !request.loading.isFinished else { return }
                if let failure { request.loading.finishLoading(with: failure) } else { request.loading.finishLoading() }
            }
        }
        return true
    }

    func resourceLoader(_ resourceLoader: AVAssetResourceLoader, didCancel loadingRequest: AVAssetResourceLoadingRequest) {
        requests.removeValue(forKey: ObjectIdentifier(loadingRequest))?.cancel()
    }

    /// Tries again while the phone finds another way to the computer, as
    /// when it leaves Wi-Fi; what is buffered plays on meanwhile.
    private static func patiently(_ body: () async throws -> Data) async throws -> Data {
        for wait in [1, 2, 4] {
            do {
                return try await body()
            } catch let error as RemoteError {
                throw error
            } catch {
                try await Task.sleep(for: .seconds(wait))
            }
        }
        return try await body()
    }

    private static func on(_ queue: DispatchQueue, _ body: @escaping @Sendable () -> Void) async {
        await withCheckedContinuation { done in
            queue.async {
                body()
                done.resume()
            }
        }
    }
}
