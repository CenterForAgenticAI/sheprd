import Foundation

/// A terminal's recorded output in asciicast v2, what `asciinema rec`
/// writes: a JSON header, then one `[seconds, "o", text]` line per chunk.
/// The Labs renderer replays one until the live `term_bytes` stream is
/// wired up, and the emulator's tests read them
/// (`ios/tools/term_fixtures.py` writes ours).
public struct TermRecording: Sendable {
    public struct Chunk: Equatable, Sendable {
        /// Seconds from the start of the recording.
        public var time: Double
        public var data: Data
    }

    public enum Failure: Error, Equatable {
        case header
        case line(Int)
    }

    public var columns: Int
    public var rows: Int
    public var title: String?
    public var chunks: [Chunk]

    public init(columns: Int, rows: Int, title: String? = nil, chunks: [Chunk]) {
        self.columns = columns
        self.rows = rows
        self.title = title
        self.chunks = chunks
    }

    /// Reads a recording; input events and markers are skipped.
    public init(cast: Data) throws {
        let lines = cast.split(separator: UInt8(ascii: "\n"), omittingEmptySubsequences: true)
        guard let first = lines.first,
              let header = try? JSONSerialization.jsonObject(with: Data(first)) as? [String: Any],
              header["version"] as? Int == 2,
              let columns = header["width"] as? Int, let rows = header["height"] as? Int, columns > 0, rows > 0
        else { throw Failure.header }
        self.columns = columns
        self.rows = rows
        title = header["title"] as? String
        chunks = []
        for (index, line) in lines.dropFirst().enumerated() {
            guard let event = try? JSONSerialization.jsonObject(with: Data(line)) as? [Any], event.count >= 3,
                  let time = (event[0] as? NSNumber)?.doubleValue, let kind = event[1] as? String,
                  let text = event[2] as? String
            else { throw Failure.line(index + 2) }
            guard kind == "o" else { continue }
            chunks.append(Chunk(time: time, data: Data(text.utf8)))
        }
    }

    /// Every chunk at once, as one write.
    public var bytes: Data { chunks.reduce(into: Data()) { $0.append($1.data) } }

    /// How long the recording runs.
    public var duration: Double { chunks.last?.time ?? 0 }

    /// The recording as a pane's stream: the first chunk as the attach's
    /// paint (`.reset`), the rest as output at the pace recorded, divided
    /// by `speed`; 0 sends everything at once. Ends with `.ended`.
    public func events(speed: Double = 1) -> AsyncStream<TermStreamEvent> {
        events(speed: speed) { deadline in
            try await Task.sleep(until: deadline, clock: .continuous)
            return .now
        }
    }

    func events(
        speed: Double,
        waitUntil: @escaping @Sendable (ContinuousClock.Instant) async throws -> ContinuousClock.Instant
    ) -> AsyncStream<TermStreamEvent> {
        let chunks = chunks
        return AsyncStream { continuation in
            let task = Task {
                var start = ContinuousClock.now
                for (index, chunk) in chunks.enumerated() {
                    if speed > 0, chunk.time > 0 {
                        let deadline = start + .seconds(chunk.time / speed)
                        guard let now = try? await waitUntil(deadline) else { break }
                        // Absorb normal jitter with absolute deadlines. Treat
                        // longer stalls as pauses instead of replaying a backlog.
                        let delay = deadline.duration(to: now)
                        if delay > .milliseconds(50) { start += delay }
                    }
                    if Task.isCancelled { break }
                    continuation.yield(index == 0 ? .reset(chunk.data) : .bytes(chunk.data))
                }
                continuation.yield(.ended)
                continuation.finish()
            }
            continuation.onTermination = { _ in task.cancel() }
        }
    }

    /// Ten seconds at 12,000 lines/s. Two batches per 120 Hz refresh leave
    /// room for scheduling jitter. Reuse the payloads so the benchmark
    /// doesn't measure allocating and retaining 120,000 lines of input.
    public static func sustainedFlood(columns: Int = 60) -> TermRecording {
        let blocks = flood(lines: 1_200, columns: columns, batch: 50).chunks
        let chunks = (0..<2_400).map { index in
            Chunk(time: Double(index) / 240, data: blocks[index % blocks.count].data)
        }
        return TermRecording(columns: columns, rows: 24, title: "flood", chunks: chunks)
    }

    /// Output as fast as `yes` or `cat` of a big file makes it: `lines`
    /// numbered, colored lines, for scrollback and flood timing.
    public static func flood(lines: Int, columns: Int = 80) -> TermRecording {
        flood(lines: lines, columns: columns, batch: 200)
    }

    private static func flood(lines: Int, columns: Int, batch: Int) -> TermRecording {
        let colors = [31, 32, 33, 34, 35, 36]
        var chunks: [Chunk] = []
        var block = ""
        for line in 0..<lines {
            let color = colors[line % colors.count]
            let text = "\u{1B}[\(color)m\(String(format: "%6d", line))\u{1B}[0m the quick brown fox jumps over the lazy dog "
            block += String(text.prefix(columns + 9)) + "\r\n"
            if (line + 1).isMultiple(of: batch) || line == lines - 1 {
                chunks.append(Chunk(time: Double(chunks.count) * 0.016, data: Data(block.utf8)))
                block = ""
            }
        }
        return TermRecording(columns: columns, rows: 24, title: "flood", chunks: chunks)
    }
}
