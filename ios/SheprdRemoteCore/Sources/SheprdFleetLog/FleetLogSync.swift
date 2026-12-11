import Foundation
import SheprdRemoteCore

/// One sync of this phone's copy with one computer of the fleet, over
/// `POST /api/v2/fleet/sync`: the phone takes what the computer has and it
/// lacks, checking every operation itself, then hands over what the
/// computer lacks, its own signed operations among them. Any computer the
/// phone reaches will do, so the phone carries operations between
/// computers that cannot reach each other, and needs no one computer.
public enum FleetLogSync {
    /// Rounds one sync takes each way, at most.
    public static let maxRounds = 16
    /// Operations one answer may carry: a computer's answer stops at 256
    /// KiB, and every operation is more than 100 bytes.
    public static let maxAnswerOps = 4096
    /// The base64url text of one answer's operations: 256 KiB, and room.
    public static let maxAnswerText = 512 * 1024
    /// Maximum base64url length of a checkpoint operation (`MAX_OP = 16 KiB`).
    public static let maxCheckpointOpText = 16 * 1024 / 3 * 4 + 4
    /// Maximum base64url length of a checkpoint state (`MAX_STATE = 8 MiB`).
    public static let maxCheckpointStateText = 8 * 1024 * 1024 / 3 * 4 + 4
    /// Maximum retained admission proofs carried beside a checkpoint snapshot.
    public static let maxCheckpointAdmissions = 32
    /// Maximum retained phone link proofs carried beside a checkpoint snapshot
    /// (`(MAX_HOSTS + MAX_COMPUTERS) * MAX_PHONES = 4352`).
    public static let maxCheckpointLinks = 4352
    /// Maximum base64url length of a retained `Body::Link` proof op (`1024` bytes raw).
    public static let maxCheckpointLinkOpText = 1024 / 3 * 4 + 4
    /// Maximum retained member rotation proofs carried beside a checkpoint snapshot.
    public static let maxCheckpointRotations = 32
    /// Maximum retained host-removal proofs carried beside a checkpoint snapshot
    /// (`MAX_HOSTS + MAX_COMPUTERS = 272`).
    public static let maxCheckpointHostRemovals = 272
    /// Exact base64url length of a compressed 33-byte SEC1 verifying key.
    public static let checkpointHostRemovalKeyTextLength = 44

    public struct Outcome: Sendable {
        public let replica: FleetReplica
        /// The computer's heads after the sync.
        public let heads: [String]
        /// How many of this phone's operations the computer refused.
        public let refused: Int
        /// Operations this phone signed that the computer still lacks after
        /// the sync: refused, held waiting, or not yet sent. Only without
        /// any did they reach it.
        public let undelivered: Bool
    }

    /// Heads one sync request may name (`web/fleet.rs::MAX_HEADS`).
    private static let maxHeads = 64
    /// Distinct operation ids tracked per sync exchange.
    private static let maxSeen = 4096

    /// Tracks the minimal DAG frontier of verified operations seen during a
    /// paginated sync so the computer's `missing_for` advances past each page
    /// even when the phone and computer diverged beyond 256 KiB.
    private struct Frontier {
        var heads: Set<String> = []
        var seen: Set<String> = []

        mutating func merge(_ newHeads: [String]) {
            for head in newHeads {
                guard heads.count < FleetLogSync.maxHeads else { break }
                let id = head.lowercased()
                if !seen.contains(id) {
                    heads.insert(id)
                }
            }
        }

        mutating func advance(_ ops: [String]) -> Bool {
            var progressed = false
            for text in ops {
                guard let data = Base64URL.decode(text),
                      let op = try? Fleet.Op.decode(data),
                      let id = try? op.id().hexString.lowercased()
                else { continue }
                guard !seen.contains(id) else { continue }
                guard seen.count < FleetLogSync.maxSeen else { break }
                seen.insert(id)
                progressed = true
                for parent in op.parents {
                    heads.remove(parent.hexString.lowercased())
                }
                heads.insert(id)
                trim()
            }
            return progressed
        }

        mutating func advance(checkpoint: API.FleetCheckpoint?) -> Bool {
            guard let checkpoint,
                  let data = Base64URL.decode(checkpoint.op),
                  let op = try? Fleet.Op.decode(data),
                  let id = try? op.id().hexString.lowercased(),
                  !seen.contains(id),
                  seen.count < FleetLogSync.maxSeen
            else { return false }
            seen.insert(id)
            heads.insert(id)
            trim()
            return true
        }

        func bounded(limit: Int = FleetLogSync.maxHeads) -> [String] {
            let observed = heads.filter { seen.contains($0) }.sorted()
            if observed.count >= limit {
                return Array(observed.prefix(limit))
            }
            let remaining = heads.filter { !seen.contains($0) }.sorted()
            return observed + remaining.prefix(limit - observed.count)
        }

        private mutating func trim() {
            while heads.count > FleetLogSync.maxHeads {
                if let initial = heads.first(where: { !seen.contains($0) }) {
                    heads.remove(initial)
                } else if let oldest = heads.sorted().first {
                    heads.remove(oldest)
                } else {
                    break
                }
            }
        }
    }

    /// Syncs `replica` (nil: no copy yet, which then starts from the
    /// computer's history — from `Found` for `fleet`, or from a pruned
    /// checkpoint signed by one of `trustedSigners`) with the computer
    /// `client` reaches. Nothing a computer answers can make the phone drop
    /// its copy: a bad answer fails this sync alone.
    public static func run(
        fleet: String, me: String, replica: FleetReplica?, with client: FleetClient,
        trustedSigners: [String] = [],
        now: @Sendable () -> Date = { Date() }
    ) async throws -> Outcome {
        var replica = replica
        var heads = try await pull(
            fleet: fleet, me: me, into: &replica, from: client,
            trustedSigners: trustedSigners, now: now, rounds: 1
        )
        guard var replica else { throw FleetLogError.unfounded }
        var refused = 0
        var pushFrontier = Frontier()
        pushFrontier.merge(heads)
        for _ in 0..<maxRounds {
            let (ops, more, checkpoint) = try replica.missing(for: pushFrontier.bounded(), at: now())
            guard !ops.isEmpty || checkpoint != nil else { break }
            let cpProgressed = pushFrontier.advance(checkpoint: checkpoint)
            let progressed = pushFrontier.advance(ops) || cpProgressed
            let answer = try await client.sync(
                ops, heads: replica.known, fleet: fleet, checkpoint: checkpoint
            )
            try check(answer, fleet: fleet)
            refused += answer.refused
            replica = try replica.applying(answer.ops, checkpoint: answer.checkpoint, at: now())
            let moved = answer.heads != heads
            heads = answer.heads
            pushFrontier.merge(heads)
            if !progressed || (!more && !moved) { break }
        }
        var pulled: FleetReplica? = replica
        heads = try await pull(
            fleet: fleet, me: me, into: &pulled, from: client,
            trustedSigners: trustedSigners, now: now, rounds: maxRounds
        )
        let final = pulled ?? replica
        let left = try final.missing(for: heads, at: now())
        let hasMine: ([String]) -> Bool = { list in
            list.contains { text in
                Base64URL.decode(text).flatMap { try? Fleet.Op.decode($0) }?.signer.hexString == me.lowercased()
            }
        }
        let undelivered = left.more
            || hasMine(left.ops)
            || (left.checkpoint != nil && hasMine((try? final.missing(for: [], at: now()).ops) ?? []))
        return Outcome(replica: final, heads: heads, refused: refused, undelivered: undelivered)
    }

    /// Takes what the computer has, `rounds` answers at most, stopping once
    /// it has no more or an answer repeats only operations already seen in
    /// this pull. Answers its heads.
    private static func pull(
        fleet: String, me: String, into replica: inout FleetReplica?, from client: FleetClient,
        trustedSigners: [String], now: () -> Date, rounds: Int
    ) async throws -> [String] {
        var heads: [String] = []
        var frontier = Frontier()
        if let replica { frontier.merge(replica.known) }
        for _ in 0..<rounds {
            let answer = try await client.sync([], heads: frontier.bounded(), fleet: fleet)
            try check(answer, fleet: fleet)
            heads = answer.heads
            let next = try replica.map { try $0.applying(answer.ops, checkpoint: answer.checkpoint, at: now()) }
                ?? FleetReplica.apply(
                    fleet: fleet, me: me, log: nil, ops: answer.ops,
                    checkpoint: answer.checkpoint, trustedSigners: trustedSigners, at: now()
                )
            replica = next
            // Only advance the frontier when every refusal was a verified
            // capacity refusal (`full`): forged or invalid operations must
            // never count as progress, while a full log still advances past
            // ordinary operations to receive later removals.
            guard next.refused <= next.full else { break }
            let cpProgressed = frontier.advance(checkpoint: answer.checkpoint)
            let progressed = frontier.advance(answer.ops) || cpProgressed
            frontier.merge(next.known)
            // Stop once the computer has no more pages or repeats operations
            // already seen in this exchange.
            guard answer.more, progressed else { break }
        }
        return heads
    }

    private static func check(_ answer: API.FleetApplied, fleet: String) throws {
        guard answer.fleet.lowercased() == fleet.lowercased() else { throw FleetLogSyncError.otherFleet }
        guard answer.ops.count <= maxAnswerOps,
              answer.ops.reduce(0, { $0 + $1.utf8.count }) <= maxAnswerText
        else { throw FleetLogSyncError.bounds }
        if let checkpoint = answer.checkpoint {
            let admissions = checkpoint.admissions ?? []
            let links = checkpoint.links ?? []
            let rotations = checkpoint.rotations ?? []
            let hostRemovals = checkpoint.hostRemovals ?? []
            let hostRemovalKeys = checkpoint.hostRemovalKeys ?? []
            guard checkpoint.op.utf8.count <= maxCheckpointOpText,
                  checkpoint.state.utf8.count <= maxCheckpointStateText,
                  admissions.count <= maxCheckpointAdmissions,
                  admissions.allSatisfy({ $0.utf8.count <= maxCheckpointOpText }),
                  links.count <= maxCheckpointLinks,
                  links.allSatisfy({ $0.utf8.count <= maxCheckpointLinkOpText }),
                  rotations.count <= maxCheckpointRotations,
                  rotations.allSatisfy({ $0.utf8.count <= maxCheckpointOpText }),
                  hostRemovals.count <= maxCheckpointHostRemovals,
                  hostRemovals.allSatisfy({ $0.utf8.count <= maxCheckpointOpText }),
                  hostRemovalKeys.count <= maxCheckpointHostRemovals,
                  hostRemovalKeys.allSatisfy({ $0.utf8.count == checkpointHostRemovalKeyTextLength })
            else { throw FleetLogSyncError.bounds }
        }
    }
}

/// Why a sync with one computer failed: its fault, never the copy's, so the
/// copy stays as it is.
public enum FleetLogSyncError: Error, Equatable, Sendable {
    /// It answered for another fleet.
    case otherFleet
    /// Its answer is over a bound.
    case bounds
}
