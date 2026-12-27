/// What people call a picture's format.
public enum PictureType {
    /// The name of a picture's MIME type, such as `GIF` for `image/gif`, or
    /// nil when it is not a picture's.
    public static func label(_ mimeType: String) -> String? {
        let essence = mimeType.prefix { $0 != ";" }.filter { !$0.isWhitespace }.lowercased()
        guard essence.hasPrefix("image/") else { return nil }
        switch essence.dropFirst("image/".count) {
        case "": return nil
        case "jpg", "jpeg": return "JPEG"
        case "webp": return "WebP"
        case "svg+xml": return "SVG"
        case let other: return other.uppercased()
        }
    }
}
