import SheprdRemoteCore
import UIKit

/// The demo's Library files: its pictures are drawn here, its pages and
/// files come from `DemoData`. Nothing is downloaded.
@MainActor
enum DemoLibrary {
    private struct NoFile: Error, LocalizedError {
        var errorDescription: String? { "The demo has no such file." }
    }

    /// A made-up forecast card, in colors its id picks.
    static func picture(_ item: LibrarySentItem, side: CGFloat) -> UIImage {
        let hues: [CGFloat] = [0.58, 0.08, 0.76, 0.42]
        let hue = hues[item.id.utf8.reduce(0) { $0 + Int($1) } % hues.count]
        let size = CGSize(width: side, height: side * 1.2)
        return UIGraphicsImageRenderer(size: size).image { context in
            UIColor(hue: hue, saturation: 0.35, brightness: 0.96, alpha: 1).setFill()
            context.fill(CGRect(origin: .zero, size: size))
            let card = CGRect(x: side * 0.12, y: side * 0.14, width: side * 0.76, height: side * 0.92)
            UIColor(hue: hue, saturation: 0.7, brightness: 0.72, alpha: 1).setFill()
            UIBezierPath(roundedRect: card, cornerRadius: side * 0.08).fill()
            UIColor.white.setFill()
            UIBezierPath(ovalIn: CGRect(x: card.minX + side * 0.08, y: card.minY + side * 0.08, width: side * 0.16, height: side * 0.16)).fill()
            for (index, height) in [0.22, 0.34, 0.46, 0.38, 0.26].enumerated() {
                let bar = CGRect(
                    x: card.minX + side * (0.08 + 0.125 * CGFloat(index)), y: card.maxY - side * (0.08 + CGFloat(height)),
                    width: side * 0.09, height: side * CGFloat(height)
                )
                UIColor.white.withAlphaComponent(0.85).setFill()
                UIBezierPath(roundedRect: bar, cornerRadius: side * 0.02).fill()
            }
        }
    }

    /// The item's file, as a download from a computer gives it.
    static func file(_ item: LibrarySentItem) throws -> PreviewFile {
        guard item.kept else { throw LibraryFileError.purged }
        let content: Data? = switch item.kind {
        case .media: picture(item, side: 900).jpegData(compressionQuality: 0.85)
        case .mockup, .file: DemoData.libraryText(item).map { Data($0.utf8) }
        case .link: nil
        }
        guard let data = content else { throw NoFile() }
        let temporary = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
        try data.write(to: temporary)
        return try PreviewFile(temporary: temporary, filename: item.filename)
    }
}
