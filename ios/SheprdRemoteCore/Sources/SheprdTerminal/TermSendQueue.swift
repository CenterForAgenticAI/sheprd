import Foundation
import SheprdRemoteCore

/// Pending outgoing terminal requests paired with `TermEcho`: batches
/// adjacent keys up to `TermInput.maxKeys`, and cancels an unsent printable
/// character locally when a plain backspace arrives before it is sent.
public struct TermSendQueue: Sendable {
    public struct Batch: Equatable, Sendable {
        public var send: TermInput.Send
        public var tag: Int?

        public init(send: TermInput.Send, tag: Int? = nil) {
            self.send = send
            self.tag = tag
        }
    }

    public private(set) var pending: [Batch] = []
    public private(set) var echo = TermEcho()

    public init() {}

    public var isEmpty: Bool { pending.isEmpty }

    /// Queues `sends` at `now`. A plain `"backspace"` cancels the trailing
    /// queued printable character locally instead of sending both; once a
    /// character has left in a request, backspace is queued normally to
    /// delete it on the terminal.
    public mutating func enqueue(_ sends: [TermInput.Send], at now: TermEcho.Instant, tag: Int? = nil) {
        for (index, send) in sends.enumerated() {
            let batchTag = index == sends.count - 1 ? tag : nil
            switch send {
            case let .keys(keys) where batchTag == nil:
                for key in keys {
                    if key == "backspace", cancelLastQueuedPrintable(at: now) { continue }
                    echo.queue(.keys([key]), at: now)
                    appendKey(key)
                }
            case let .keys(keys):
                echo.queue(.keys(keys), at: now)
                if let last = pending.last, last.tag == nil,
                   case let .keys(existing) = last.send,
                   existing.count + keys.count <= TermInput.maxKeys {
                    pending[pending.count - 1] = Batch(send: .keys(existing + keys), tag: batchTag)
                } else {
                    pending.append(Batch(send: .keys(keys), tag: batchTag))
                }
            case let .paste(text):
                echo.queue(.paste(text), at: now)
                pending.append(Batch(send: .paste(text), tag: batchTag))
            }
        }
    }

    /// Removes and returns the next batch to send, marking its entries in
    /// flight in `echo`.
    public mutating func popNext(at now: TermEcho.Instant) -> Batch? {
        guard !pending.isEmpty else { return nil }
        let batch = pending.removeFirst()
        switch batch.send {
        case let .keys(keys): echo.sending(keys.count, at: now)
        case .paste: echo.sending(1, at: now)
        }
        return batch
    }

    public mutating func delivered(at now: TermEcho.Instant) {
        echo.delivered(at: now)
    }

    public mutating func settle(at now: TermEcho.Instant) {
        echo.settle(at: now)
    }

    /// Drops every unsent batch and clears `echo`, returning the tags of
    /// dropped batches that had completion callbacks.
    public mutating func failAll() -> [Int] {
        let tags = pending.compactMap(\.tag)
        pending.removeAll()
        echo.clear()
        return tags
    }

    private mutating func cancelLastQueuedPrintable(at now: TermEcho.Instant) -> Bool {
        guard var last = pending.last, last.tag == nil,
              case var .keys(keys) = last.send,
              let key = keys.last, TermEcho.isCancellableKey(key)
        else { return false }
        keys.removeLast()
        if keys.isEmpty {
            pending.removeLast()
        } else {
            last.send = .keys(keys)
            pending[pending.count - 1] = last
        }
        echo.cancelLastQueued(at: now)
        return true
    }

    private mutating func appendKey(_ key: String) {
        if let last = pending.last, last.tag == nil,
           case let .keys(existing) = last.send,
           existing.count + 1 <= TermInput.maxKeys {
            pending[pending.count - 1] = Batch(send: .keys(existing + [key]), tag: nil)
        } else {
            pending.append(Batch(send: .keys([key]), tag: nil))
        }
    }
}
