import SheprdRemoteCore
import SwiftUI
import UIKit

/// The pictures Home's rows show, each drawn once into a bitmap and shared
/// by every row that shows it: an agent's tile, a status badge's disc, and
/// the pills for pull requests and tags.
///
/// A row then only hands finished images to image views. Nothing is
/// clipped, masked, or shadowed while scrolling, so Core Animation draws
/// no layer off screen, and no shape is laid out or filled per frame.
/// The cache is per appearance and text size; `HomeRowStyle` makes a new
/// one when either changes.
@MainActor
final class HomeRowArt {
    private let traits: UITraitCollection
    private var tiles: [String: UIImage] = [:]
    private var cardImage: UIImage?
    private var buttonImages: [Bool: UIImage] = [:]
    private var discs: [Home.AgentStatus: UIImage] = [:]
    private var pills: [PillKey: UIImage] = [:]
    private var symbols: [String: UIImage] = [:]
    private var glyphs: [String: UIImage] = [:]
    private var roles: [String: UIImage] = [:]

    init(traits: UITraitCollection) {
        self.traits = traits
    }

    /// The side of an agent's tile, as `AgentIcon` draws it in a row.
    nonisolated static let tileSide: CGFloat = Tokens.Size.agentIconMedium
    /// A status badge's disc with its ring, as `StatusBadge` draws it.
    nonisolated static let discSide: CGFloat = Tokens.Size.statusBadge + 3

    private var format: UIGraphicsImageRendererFormat {
        let format = UIGraphicsImageRendererFormat(for: traits)
        format.opaque = false
        return format
    }

    /// `mark`'s logo on its brand's color, or on a plain tile, as
    /// `AgentIcon` draws it.
    func tile(_ mark: String, side: CGFloat = tileSide) -> UIImage {
        let key = "\(mark)/\(side)"
        if let tile = tiles[key] { return tile }
        let brand = Tokens.agent[mark].map { UIColor($0) }
        let fill = (brand ?? .secondarySystemFill).resolvedColor(with: traits)
        let ink = (brand == nil ? UIColor.label : .white).resolvedColor(with: traits)
        let logo = UIImage(named: "Agents/\(mark)")
        let image = UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: format).image { _ in
            fill.setFill()
            UIBezierPath(roundedRect: CGRect(x: 0, y: 0, width: side, height: side), cornerRadius: side * Tokens.Ratio.tileRadius).fill()
            guard let logo, logo.size.width > 0, logo.size.height > 0 else { return }
            let box = side * Tokens.Ratio.tileGlyph
            let scale = min(box / logo.size.width, box / logo.size.height)
            let size = CGSize(width: logo.size.width * scale, height: logo.size.height * scale)
            let origin = CGPoint(x: (side - size.width) / 2, y: (side - size.height) / 2)
            logo.withTintColor(ink, renderingMode: .alwaysOriginal).draw(in: CGRect(origin: origin, size: size))
        }
        tiles[key] = image
        return image
    }

    /// What an agent acts as, as `RoleBadge` draws it.
    func role(_ role: AgentRole, side: CGFloat) -> UIImage {
        let key = "\(role.icon)/\(role.color)/\(side)"
        if let badge = roles[key] { return badge }
        let fill = UIColor(role.fill).resolvedColor(with: traits)
        let glyph = UIImage(systemName: role.symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: side, weight: .semibold))
        let image = UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: format).image { _ in
            fill.setFill()
            UIBezierPath(roundedRect: CGRect(x: 0, y: 0, width: side, height: side), cornerRadius: side * Tokens.Ratio.tileRadius).fill()
            guard let glyph, glyph.size.width > 0, glyph.size.height > 0 else { return }
            let box = side * Tokens.Ratio.tileGlyph
            let scale = min(box / glyph.size.width, box / glyph.size.height)
            let size = CGSize(width: glyph.size.width * scale, height: glyph.size.height * scale)
            let origin = CGPoint(x: (side - size.width) / 2, y: (side - size.height) / 2)
            glyph.withTintColor(.white, renderingMode: .alwaysOriginal).draw(in: CGRect(origin: origin, size: size))
        }
        roles[key] = image
        return image
    }

    /// A badge's disc in `status`'s color, in a ring of the row's own
    /// color, with its white symbol, as `StatusBadge` draws it. A working
    /// agent's disc is left bare: its dots move, in a view of their own.
    func disc(_ status: Home.AgentStatus) -> UIImage {
        if let disc = discs[status] { return disc }
        let side = Self.discSide
        let ring = UIColor.secondarySystemGroupedBackground.resolvedColor(with: traits)
        let color = UIColor(status.color).resolvedColor(with: traits)
        let symbol = Self.badgeSymbol(status).flatMap { status == .working ? nil : UIImage(systemName: $0, withConfiguration: Self.badgeWeight) }
        let image = UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: format).image { _ in
            ring.setFill()
            UIBezierPath(ovalIn: CGRect(x: 0, y: 0, width: side, height: side)).fill()
            color.setFill()
            UIBezierPath(ovalIn: CGRect(x: 1.5, y: 1.5, width: side - 3, height: side - 3)).fill()
            if let symbol {
                let size = symbol.size
                symbol.withTintColor(.white, renderingMode: .alwaysOriginal)
                    .draw(at: CGPoint(x: (side - size.width) / 2, y: (side - size.height) / 2))
            }
        }
        discs[status] = image
        return image
    }

    /// The symbol on `status`'s badge.
    static func badgeSymbol(_ status: Home.AgentStatus) -> String? {
        status.badgeSymbol
    }

    nonisolated static let badgeWeight = UIImage.SymbolConfiguration(pointSize: Tokens.Icon.badge, weight: .black)

    /// An SF Symbol painted in `color`, ready to be a layer's contents.
    func painted(_ name: String, font: UIFont, color: UIColor, weight: UIImage.SymbolWeight = .unspecified) -> UIImage? {
        let key = "\(name)/\(font.pointSize)/\(weight.rawValue)/painted/\(color.hash)"
        if let painted = symbols[key] { return painted }
        guard let symbol = symbol(name, font: font, weight: weight) else { return nil }
        let ink = color.resolvedColor(with: traits)
        let painted = UIGraphicsImageRenderer(size: symbol.size, format: format).image { _ in
            symbol.withTintColor(ink, renderingMode: .alwaysOriginal).draw(at: .zero)
        }
        symbols[key] = painted
        return painted
    }

    /// A status line's mark as `StatusGlyph` draws it, the orbit at the top
    /// of its turn: its track is even all round, so turning the picture
    /// turns only the arc.
    func statusGlyph(_ glyph: ChatStatusLine.Glyph, side: CGFloat, symbols: Bool) -> UIImage {
        let key = "\(glyph.rawValue)/\(side)/\(symbols)"
        if let image = glyphs[key] { return image }
        let color = UIColor(glyph.color).resolvedColor(with: traits)
        let symbol = symbols ? glyph.symbol.flatMap {
            UIImage(systemName: $0, withConfiguration: UIImage.SymbolConfiguration(pointSize: side, weight: .semibold))
        } : nil
        let size = CGSize(width: side, height: side)
        let image = UIGraphicsImageRenderer(size: size, format: format).image { renderer in
            if let symbol, symbol.size.width > 0, symbol.size.height > 0 {
                let scale = min(side / symbol.size.width, side / symbol.size.height)
                let fitted = CGSize(width: symbol.size.width * scale, height: symbol.size.height * scale)
                let origin = CGPoint(x: (side - fitted.width) / 2, y: (side - fitted.height) / 2)
                symbol.withTintColor(color, renderingMode: .alwaysOriginal).draw(in: CGRect(origin: origin, size: fitted))
                return
            }
            let context = renderer.cgContext
            for mark in glyph.marks(side: side) {
                let ink = color.withAlphaComponent(mark.opacity).cgColor
                context.saveGState()
                context.addPath(mark.path)
                if let stroke = mark.stroke {
                    context.setStrokeColor(ink)
                    context.setLineWidth(stroke.lineWidth)
                    context.setLineCap(stroke.lineCap)
                    if !stroke.dash.isEmpty { context.setLineDash(phase: stroke.dashPhase, lengths: stroke.dash) }
                    context.strokePath()
                } else {
                    context.setFillColor(ink)
                    context.fillPath()
                }
                context.restoreGState()
            }
        }
        glyphs[key] = image
        return image
    }

    /// A question's card: rounded, edged in the color of an agent that
    /// needs you, as `AnswerCard` draws it. It stretches to any size from
    /// its middle, so every card shares one small bitmap.
    func card() -> UIImage {
        if let cardImage { return cardImage }
        let radius: CGFloat = 22
        let side = radius * 2 + 2
        let fill = UIColor.secondarySystemGroupedBackground.resolvedColor(with: traits)
        let edge = UIColor(Home.AgentStatus.blocked.color).resolvedColor(with: traits).withAlphaComponent(0.35)
        let image = UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: format).image { _ in
            let bounds = CGRect(x: 0, y: 0, width: side, height: side)
            fill.setFill()
            UIBezierPath(roundedRect: bounds, cornerRadius: radius).fill()
            edge.setStroke()
            let border = UIBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), cornerRadius: radius - 0.5)
            border.lineWidth = 1
            border.stroke()
        }
        let card = image.resizableImage(withCapInsets: UIEdgeInsets(top: radius, left: radius, bottom: radius, right: radius))
        cardImage = card
        return card
    }

    /// Stretchable rounded-capsule background for question-card answer buttons.
    /// Avoids `UIButton.Configuration.glass()` visual-effect subview hierarchies
    /// inside recycled table cells, eliminating `prepareForReuse` visibility
    /// cascades during fast flings.
    func cardButton(prominent: Bool) -> UIImage {
        if let image = buttonImages[prominent] { return image }
        let radius: CGFloat = 18
        let side = radius * 2 + 2
        let image = UIGraphicsImageRenderer(size: CGSize(width: side, height: side), format: format).image { _ in
            let bounds = CGRect(x: 0, y: 0, width: side, height: side)
            if prominent {
                UIColor(Home.AgentStatus.blocked.color).resolvedColor(with: traits).setFill()
                UIBezierPath(roundedRect: bounds, cornerRadius: radius).fill()
            } else {
                UIColor.tertiarySystemFill.resolvedColor(with: traits).setFill()
                UIBezierPath(roundedRect: bounds, cornerRadius: radius).fill()
                UIColor.separator.resolvedColor(with: traits).withAlphaComponent(0.35).setStroke()
                let border = UIBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), cornerRadius: radius - 0.5)
                border.lineWidth = 1
                border.stroke()
            }
        }
        let stretched = image.resizableImage(withCapInsets: UIEdgeInsets(top: radius, left: radius, bottom: radius, right: radius))
        buttonImages[prominent] = stretched
        return stretched
    }

    /// `text` on a capsule tinted with `color`, after `symbol` when given,
    /// as `PullRequestPill`, `UnopenedPill`, and `TagPill` draw it.
    /// A tinted capsule: `color` at `Tokens.Opacity.tint` under words and a
    /// glyph in `ink`, the color's text shade (the color itself when nil).
    func pill(_ text: String, font: UIFont, color: UIColor, ink: UIColor? = nil, horizontal: CGFloat, vertical: CGFloat, symbol: String? = nil) -> UIImage {
        let key = PillKey(text: text, color: color, ink: ink, font: font.fontName, size: font.pointSize, horizontal: horizontal, symbol: symbol)
        if let pill = pills[key] { return pill }
        let tint = color.resolvedColor(with: traits)
        let ink = (ink ?? color).resolvedColor(with: traits)
        let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: ink]
        let measured = (text as NSString).size(withAttributes: attributes)
        let glyph = symbol.flatMap {
            UIImage(systemName: $0, withConfiguration: UIImage.SymbolConfiguration(pointSize: Tokens.Icon.xs, weight: .semibold))
        }
        let glyphWidth = glyph.map { ceil($0.size.width) + 3 } ?? 0
        let size = CGSize(width: glyphWidth + ceil(measured.width) + horizontal * 2, height: ceil(font.lineHeight) + vertical * 2)
        let image = UIGraphicsImageRenderer(size: size, format: format).image { _ in
            tint.withAlphaComponent(Tokens.Opacity.tint).setFill()
            UIBezierPath(roundedRect: CGRect(origin: .zero, size: size), cornerRadius: size.height / 2).fill()
            if let glyph {
                glyph.withTintColor(ink, renderingMode: .alwaysOriginal)
                    .draw(at: CGPoint(x: horizontal, y: (size.height - glyph.size.height) / 2))
            }
            (text as NSString).draw(at: CGPoint(x: horizontal + glyphWidth, y: vertical), withAttributes: attributes)
        }
        pills[key] = image
        return image
    }

    /// An SF Symbol at `font`'s size, for a text attachment or an image view.
    func symbol(_ name: String, font: UIFont, weight: UIImage.SymbolWeight = .unspecified) -> UIImage? {
        let key = "\(name)/\(font.pointSize)/\(weight.rawValue)"
        if let symbol = symbols[key] { return symbol }
        var configuration = UIImage.SymbolConfiguration(font: font)
        if weight != .unspecified {
            configuration = configuration.applying(UIImage.SymbolConfiguration(weight: weight))
        }
        let symbol = UIImage(systemName: name, withConfiguration: configuration)
        symbols[key] = symbol
        return symbol
    }

    private struct PillKey: Hashable {
        let text: String
        let color: UIColor
        let ink: UIColor?
        let font: String
        let size: CGFloat
        let horizontal: CGFloat
        let symbol: String?
    }
}
