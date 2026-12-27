import Testing
@testable import SheprdRemoteCore

@Test func aPictureTypeIsNamedAsPeopleSayIt() {
    #expect(PictureType.label("image/gif") == "GIF")
    #expect(PictureType.label("Image/GIF; q=1") == "GIF")
    #expect(PictureType.label("image/jpg") == "JPEG")
    #expect(PictureType.label("image/webp") == "WebP")
    #expect(PictureType.label("image/") == nil)
    #expect(PictureType.label("video/mp4") == nil)
}
