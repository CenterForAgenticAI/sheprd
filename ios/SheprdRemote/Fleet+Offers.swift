import Foundation
import os
import SheprdRemoteCore

private let log = Logger(subsystem: "so.pen.herdr.remote", category: "fleet")

/// What the phone offers its computers to keep, and reads back: a
/// computer's tags and the text shortcuts. Each offer waits for the one
/// before it to the same computer, and only the latest edit goes.
extension Fleet {
    /// Offers `computer` this phone's copy of its tags. A computer that is
    /// away or too old to keep tags refuses; the copy stays, and its next
    /// home brings this back.
    func offerTags(for computer: Computer) {
        guard tagOffers.begin(computer.device, computer, edit: computer.tagsUpdatedMs) else { return }
        let offer = Home.Tags(tags: computer.tags, updatedMs: computer.tagsUpdatedMs)
        Task {
            defer {
                if let next = tagOffers.finish(computer.device) { offerTags(for: next) }
            }
            guard let answer = try? await call(computer.device, { client, token in
                try await client.offerTags(offer, bearer: token)
            }) else { return }
            onTagsAnswer?(answer, computer)
        }
    }

    /// Reads a computer's text shortcuts. A failure leaves the copy here;
    /// the computer's next report after it is back asks again.
    func fetchShortcuts(from device: String) {
        Task {
            do {
                let copy = try await call(device) { client, token in try await client.shortcuts(bearer: token) }
                onShortcuts?(copy, nil, device)
            } catch {
                log.error("could not read shortcuts: \(String(describing: error), privacy: .public)")
                onShortcutsFetchFailed?(device)
            }
        }
    }

    /// Offers a computer this phone's text shortcuts. An edit made while
    /// another offer goes waits for it, and only the latest does.
    func offerShortcuts(_ offer: TextShortcuts, to device: String) {
        guard shortcutOffers.begin(device, offer, edit: offer.updatedMs) else { return }
        Task {
            defer {
                if let next = shortcutOffers.finish(device) { offerShortcuts(next, to: device) }
            }
            do {
                let answer = try await call(device) { client, token in try await client.offerShortcuts(offer, bearer: token) }
                onShortcuts?(answer, offer, device)
            } catch {
                log.error("could not offer shortcuts: \(String(describing: error), privacy: .public)")
            }
        }
    }
}
