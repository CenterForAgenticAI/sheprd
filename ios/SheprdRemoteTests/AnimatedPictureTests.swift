import ImageIO
@testable import SheprdRemote
import SheprdRemoteCore
import Testing
import UIKit
import UniformTypeIdentifiers

@MainActor
struct AnimatedPictureTests {
    /// Red, then blue, 50 ms each, played once by the file's own count.
    private func gif(frames: [UIColor] = [.red, .blue]) throws -> Data {
        let data = NSMutableData()
        let file = try #require(CGImageDestinationCreateWithData(data, UTType.gif.identifier as CFString, frames.count, nil))
        for color in frames {
            let format = UIGraphicsImageRendererFormat()
            format.scale = 1
            let frame = UIGraphicsImageRenderer(size: CGSize(width: 8, height: 4), format: format).image { context in
                color.setFill()
                context.fill(CGRect(x: 0, y: 0, width: 8, height: 4))
            }
            let delay = [kCGImagePropertyGIFDictionary: [kCGImagePropertyGIFDelayTime: 0.05]] as CFDictionary
            CGImageDestinationAddImage(file, try #require(frame.cgImage), delay)
        }
        #expect(CGImageDestinationFinalize(file))
        return data as Data
    }

    @Test func onlyAFileWithSeveralFramesAnimates() throws {
        let moving = try #require(DecodedPicture(data: gif()))
        #expect(moving.animation != nil)
        #expect(SharedAnimation(moving) != nil)
        let still = try #require(DecodedPicture(data: gif(frames: [.red])))
        #expect(still.animation == nil)
        #expect(SharedAnimation(still) == nil)
        #expect(DecodedPicture(data: Data("not a picture".utf8)) == nil)
    }

    @Test func aRowKeepsWhatItDecoded() throws {
        let fields = ["data": try gif().base64EncodedString(), "mime_type": "image/gif"]
        let image = try JSONDecoder().decode(ChatImage.self, from: JSONEncoder().encode(fields))
        let first = try #require(DecodedPicture.row(image))
        #expect(DecodedPicture.row(image)?.image === first.image)
    }

    @Test func aGIFThatPlaysOnceLoopsWhileInAWindow() async throws {
        let picture = try #require(DecodedPicture(data: gif()))
        let view = CountingView(frame: CGRect(x: 0, y: 0, width: 8, height: 4))
        view.show(picture, plays: true)
        #expect(!view.isPlaying)

        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 100, height: 100))
        window.addSubview(view)
        #expect(view.isPlaying)
        view.frames = 0
        // Two frames are one pass; more means it went around again.
        for _ in 0..<200 where view.frames < 6 { try await Task.sleep(for: .milliseconds(20)) }
        #expect(view.frames >= 6)

        view.removeFromSuperview()
        #expect(!view.isPlaying)
        let stopped = view.frames
        try await Task.sleep(for: .milliseconds(250))
        #expect(view.frames == stopped)
    }

    @Test func itHoldsStillWhenAnimatedImagesAreOff() throws {
        let picture = try #require(DecodedPicture(data: gif()))
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 100, height: 100))
        let view = LoopingImageView(frame: .zero)
        window.addSubview(view)
        view.show(picture, plays: false)
        #expect(!view.isPlaying)
        #expect(view.image === picture.image)
        view.show(picture, plays: true)
        #expect(view.isPlaying)
        // As when the viewer's page is swiped past.
        view.show(picture, plays: false)
        #expect(!view.isPlaying)
    }

    @Test func itsMemoryCountsThePixelsItDraws() throws {
        let data = try gif()
        let picture = try #require(DecodedPicture(data: data))
        #expect(picture.memory == data.count + 8 * 4 * 4)
    }
}

private final class CountingView: LoopingImageView {
    var frames = 0
    override var image: UIImage? {
        didSet { frames += 1 }
    }
}
