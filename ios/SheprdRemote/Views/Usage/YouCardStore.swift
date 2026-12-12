import SheprdRemoteCore
import UIKit

/// The You share cards read from each computer, per range and design, so
/// the design picker shows a card read a moment ago at once. Bounded: the
/// oldest cards go once it holds more than `limit`.
@MainActor
@Observable
final class YouCardStore {
    static let shared = YouCardStore()

    struct Key: Hashable {
        var device: String
        var range: YouSummary.Range
        var design: YouCardDesign
    }

    /// How long a card read stays current before the picker reads it again.
    static let freshFor: TimeInterval = 5 * 60
    /// The most cards kept; four designs for three ranges.
    static let limit = 12

    private(set) var phases: [Key: CardPreviewPhase] = [:]
    /// Computers whose Sheprd draws no card yet (they answer 404).
    private(set) var tooOld: Set<String> = []
    private var readAt: [Key: Date] = [:]

    func phase(_ key: Key) -> CardPreviewPhase {
        phases[key] ?? .loading
    }

    /// Reads `key` unless it is being read or was read within `freshFor`.
    func load(_ key: Key, model: AppModel) async {
        switch phases[key] {
        case .loading?:
            return
        case .ready?:
            if let at = readAt[key], Date.now.timeIntervalSince(at) < Self.freshFor { return }
        case .failed?, nil:
            break
        }
        // A card already shown stays while it is read again.
        if phases[key]?.image == nil { phases[key] = .loading }
        do {
            let data = try await Self.card(key, model: model)
            guard let image = await Self.decode(data) else {
                phases[key] = .failed("The card could not be read.")
                return
            }
            phases[key] = .ready(image)
            readAt[key] = .now
            tooOld.remove(key.device)
            trim()
        } catch RemoteError.status(404, _) {
            tooOld.insert(key.device)
            phases[key] = nil
        } catch is CancellationError {
            if phases[key]?.image == nil { phases[key] = nil }
        } catch let error as URLError where error.code == .cancelled {
            if phases[key]?.image == nil { phases[key] = nil }
        } catch {
            phases[key] = .failed("Could not make the card: \(error.localizedDescription)")
        }
    }

    private func trim() {
        guard readAt.count > Self.limit else { return }
        for (key, _) in readAt.sorted(by: { $0.value < $1.value }).prefix(readAt.count - Self.limit) {
            readAt[key] = nil
            phases[key] = nil
        }
    }

    /// The card PNG: the bundled sample of the design for a demo computer,
    /// else the one the computer draws.
    private static func card(_ key: Key, model: AppModel) async throws -> Data {
        if DemoFleet.owns(key.device) {
            guard let url = Bundle.main.url(forResource: key.design.demoResource, withExtension: "png") else {
                throw CocoaError(.fileNoSuchFile)
            }
            return try Data(contentsOf: url)
        }
        let offsetMinutes = TimeZone.current.secondsFromGMT() / 60
        return try await model.fleet.call(key.device) { client, token in
            try await client.youCard(key.range, design: key.design, offsetMinutes: offsetMinutes, bearer: token)
        }
    }

    /// Decodes the PNG off the main thread, ready to draw.
    private static func decode(_ data: Data) async -> UIImage? {
        await Task.detached(priority: .userInitiated) {
            UIImage(data: data)?.preparingForDisplay()
        }.value
    }
}
