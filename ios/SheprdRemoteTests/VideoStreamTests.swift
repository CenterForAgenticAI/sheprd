import AVFoundation
@testable import SheprdRemote
import SheprdRemoteCore
import Testing
import UIKit

/// A video served a part at a time, as a computer does.
private actor PartServer {
    private let bytes: Data
    private(set) var sent: Int64 = 0
    private var failures: Int

    init(_ bytes: Data, failures: Int = 0) {
        self.bytes = bytes
        self.failures = failures
    }

    func part(_ range: Range<Int64>) throws -> Data {
        if failures > 0 {
            failures -= 1
            throw URLError(.networkConnectionLost)
        }
        sent += Int64(range.count)
        return bytes.subdata(in: Int(range.lowerBound)..<Int(range.upperBound))
    }
}

@MainActor
struct VideoStreamTests {
    /// Four seconds of noise, so its size is far more than its index.
    private func movie() async throws -> Data {
        let url = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).mp4")
        defer { try? FileManager.default.removeItem(at: url) }
        let writer = try AVAssetWriter(outputURL: url, fileType: .mp4)
        let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: 320, AVVideoHeightKey: 180,
        ])
        let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: nil)
        writer.add(input)
        #expect(writer.startWriting())
        writer.startSession(atSourceTime: .zero)
        for frame in 0..<40 {
            var buffer: CVPixelBuffer?
            CVPixelBufferCreate(nil, 320, 180, kCVPixelFormatType_32BGRA, nil, &buffer)
            let pixels = try #require(buffer)
            CVPixelBufferLockBaseAddress(pixels, [])
            arc4random_buf(CVPixelBufferGetBaseAddress(pixels), CVPixelBufferGetDataSize(pixels))
            CVPixelBufferUnlockBaseAddress(pixels, [])
            while !input.isReadyForMoreMediaData { try await Task.sleep(for: .milliseconds(5)) }
            #expect(adaptor.append(pixels, withPresentationTime: CMTime(value: CMTimeValue(frame), timescale: 10)))
        }
        input.markAsFinished()
        await writer.finishWriting()
        return try Data(contentsOf: url)
    }

    @Test func aVideoIsReadAndDrawnFromParts() async throws {
        let bytes = try await movie()
        let server = PartServer(bytes, failures: 1)
        let stream = try #require(VideoStream(name: "clip.MP4", size: Int64(bytes.count)) { try await server.part($0) })
        let seconds = try await stream.asset.load(.duration).seconds
        #expect(abs(seconds - 4) < 0.2)
        let frame = try await AVAssetImageGenerator(asset: stream.asset).image(at: .zero).image
        #expect(frame.width == 320 && frame.height == 180)
    }

    @Test func aVideoPlaysAndSeeks() async throws {
        let bytes = try await movie()
        let server = PartServer(bytes)
        let stream = try #require(VideoStream(name: "clip.mp4", size: Int64(bytes.count)) { try await server.part($0) })
        let key = ChatVideoKey(
            pane: PaneKey(device: "d", pane: "p"), entry: 1,
            video: try #require(ChatVideo(.paragraph("[Clip](/tmp/clip.mp4)")))
        )
        let videos = ChatVideos()
        videos.play(key, stream)
        let playback = try #require(videos.playback(key))
        try await wait { playback.seconds > 0.3 }
        #expect(playback.isPlaying && playback.problem == nil)
        #expect(abs(playback.length - 4) < 0.2)
        playback.pause()
        playback.scrubbing(true)
        playback.scrub(to: 3)
        playback.scrubbing(false)
        try await wait { abs(playback.player.currentTime().seconds - 3) < 0.05 }
        #expect(!playback.isPlaying)
        // Dictation takes the microphone while it plays.
        playback.play()
        videos.quiet(for: server)
        #expect(!playback.isPlaying)
        videos.leave(PaneKey(device: "d", pane: "other"))
        #expect(videos.playing != nil)
        videos.leave(key.pane)
        #expect(videos.playing == nil && playback.player.currentItem == nil)
    }

    private func wait(_ done: @MainActor () -> Bool) async throws {
        for _ in 0..<200 where !done() { try await Task.sleep(for: .milliseconds(50)) }
        #expect(done())
    }
}
