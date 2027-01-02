import SheprdRemoteCore
import SwiftUI

/// The line above the composer: what the agent is doing and for how long,
/// then the time until Sheprd stops it. With a limit and no turn, the
/// countdown stands alone. Matches Android's `RunningLine`.
struct RunningLine: View {
    struct Working {
        let startedMs: UInt64?
        let tools: [Tool]

        var title: String {
            (tools.last { $0.status == .inProgress } ?? tools.last { $0.status == .pending })?.title ?? "Thinking"
        }
    }

    /// Nil between turns.
    let working: Working?
    let limit: TimeLimit?
    /// Nil where the countdown only shows.
    var change: ((TimeLimitMenu.Action) -> Void)?

    var body: some View {
        content
            .padding(.horizontal, Tokens.Space.xl).padding(.vertical, Tokens.Space.m)
            .glassEffect(.regular, in: .capsule)
            .frame(maxWidth: ChatDocument.readableWidth)
            .padding(.horizontal, Tokens.Space.xl)
    }

    @ViewBuilder
    private var content: some View {
        if let working {
            HStack(spacing: Tokens.Space.m) {
                ProgressView().controlSize(.small)
                Text(working.title).font(.subheadline.weight(.medium)).lineLimit(1)
                Spacer(minLength: 0)
                if let started = working.startedMs {
                    Text(timerInterval: Date(timeIntervalSince1970: Double(started) / 1000)...Date.distantFuture, countsDown: false)
                        .font(.subheadline.monospacedDigit()).foregroundStyle(.secondary)
                        .multilineTextAlignment(.trailing)
                }
                if let limit, !limit.reached {
                    Rectangle().fill(.separator).frame(width: 1, height: Tokens.Icon.sm)
                    TimeLimitMenu(limit: limit, words: nil, change: change).layoutPriority(1)
                }
            }
        } else if let limit {
            if limit.reached {
                Text("\(Text("Time is up.").fontWeight(.semibold)) Send a message to go on.")
                    .font(.subheadline).frame(maxWidth: .infinity, alignment: .leading)
            } else {
                TimeLimitMenu(limit: limit, words: "Stops in", change: change)
            }
        }
    }
}

/// The time left, and what it opens at a tap.
struct TimeLimitMenu: View {
    enum Action { case extend, pick, off }

    let limit: TimeLimit
    /// Said before the time where nothing else is on the line.
    let words: String?
    let change: ((Action) -> Void)?

    var body: some View {
        if let change {
            Menu {
                Button("Add 15 minutes", systemImage: "plus") { change(.extend) }
                Button("Change time…", systemImage: "timer") { change(.pick) }
                Button("Turn off", systemImage: "xmark", role: .destructive) { change(.off) }
            } label: {
                // Only the label ticks: a menu redrawn while open closes.
                TimeLeft(limit: limit, words: words, opens: true)
                    .frame(minWidth: Tokens.Size.tapTargetIOS, minHeight: Tokens.Size.tapTargetIOS)
                    .contentShape(.rect)
            }
            .buttonStyle(.plain)
            // 44 points to tap in the room of a line of text.
            .padding(.vertical, -Tokens.Space.l)
            .accessibilityIdentifier("chat-time-limit")
            .accessibilityHint("Adds time, changes it, or turns it off")
        } else {
            TimeLeft(limit: limit, words: words, opens: false)
        }
    }
}

/// A clock ring and the time left, once a second; red in the last minute.
private struct TimeLeft: View {
    let limit: TimeLimit
    let words: String?
    let opens: Bool

    var body: some View {
        TimelineView(.periodic(from: limit.ends.addingTimeInterval(-Double(TimeLimit.longest)), by: 1)) { context in
            // A tick lands on the second it starts, or a hair before it.
            let left = limit.left(at: context.date.addingTimeInterval(0.05))
            let urgent = left <= TimeLimit.urgent
            HStack(spacing: Tokens.Space.s) {
                TimeRing(left: left, color: urgent ? Tokens.Status.blocked : Tokens.Status.working)
                if let words { Text(words).font(.subheadline.weight(.medium)) }
                Text(TimeLimit.clock(left))
                    .font(.subheadline.weight(.semibold).monospacedDigit())
                    .foregroundStyle(urgent ? Tokens.StatusInk.blocked : Tokens.StatusInk.working)
                if words != nil {
                    Spacer(minLength: 0)
                    if opens {
                        Image(systemName: "chevron.up.chevron.down").font(.footnote).foregroundStyle(.secondary)
                    }
                }
            }
            .fixedSize(horizontal: words == nil, vertical: false)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Sheprd stops the agent in \(Self.spoken(left))")
        }
    }

    private static func spoken(_ seconds: Int) -> String {
        Duration.seconds(seconds).formatted(.units(allowed: [.hours, .minutes, .seconds], width: .wide, maximumUnitCount: 2))
    }
}

/// A clock whose rim is what is left of the last hour, full before it.
private struct TimeRing: View {
    let left: Int
    let color: Color
    @ScaledMetric(relativeTo: .subheadline) private var side = Tokens.Icon.sm

    var body: some View {
        ZStack {
            Circle().stroke(color.opacity(Tokens.Opacity.orbitTrack), lineWidth: Tokens.Size.orbitStroke)
            Circle().trim(from: 0, to: min(1, Double(left) / 3600))
                .stroke(color, style: StrokeStyle(lineWidth: Tokens.Size.orbitStroke, lineCap: .round))
                .rotationEffect(.degrees(-90))
            Hands().stroke(color, style: StrokeStyle(lineWidth: Tokens.Size.orbitStroke, lineCap: .round, lineJoin: .round))
        }
        .frame(width: side, height: side)
        .accessibilityHidden(true)
    }

    private struct Hands: Shape {
        func path(in rect: CGRect) -> Path {
            Path { path in
                path.move(to: CGPoint(x: rect.midX, y: rect.minY + rect.height * 0.26))
                path.addLine(to: CGPoint(x: rect.midX, y: rect.midY))
                path.addLine(to: CGPoint(x: rect.minX + rect.width * 0.66, y: rect.minY + rect.height * 0.62))
            }
        }
    }
}

/// Picks how long the agent may go on. Matches Android's `TimeLimitSheet`.
struct TimeLimitSheet: View {
    /// A limit is counting down already, which this replaces.
    let running: Bool
    let start: (Int) -> Void
    @State private var seconds = TimeLimit.usual
    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: Tokens.Space.xl) {
                Text("Stop this chat in").font(.title2.bold()).accessibilityAddTraits(.isHeader)
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: Tokens.Space.m), count: typeSize.isAccessibilitySize ? 1 : 3),
                          spacing: Tokens.Space.m) {
                    ForEach(TimeLimit.choices, id: \.self) { choice($0) }
                }
                .haptic(.selection, trigger: seconds)
                TimelineView(.everyMinute) { context in
                    // The time itself: `context.date` is the start of the minute.
                    let end = max(context.date, .now).addingTimeInterval(Double(seconds))
                    Text("At \(end.formatted(date: .omitted, time: .shortened)) Sheprd stops the agent, even mid-task. Only you can start it again.")
                        .font(.subheadline).foregroundStyle(.secondary)
                }
                Button {
                    start(seconds)
                    dismiss()
                } label: {
                    Text(running ? "Change Timer" : "Start Timer").font(.headline)
                        .frame(maxWidth: .infinity, minHeight: Tokens.Size.tapTargetIOS - Tokens.Space.l)
                }
                .buttonKind(.prominent)
                .accessibilityIdentifier("time-limit-start")
            }
            .padding(.horizontal, Tokens.Space.xl)
            .padding(.top, Tokens.Space.xxxl + Tokens.Space.m)
        }
        .scrollBounceBehavior(.basedOnSize)
        .presentationDetents([.medium, .large])
        .presentationDragIndicator(.visible)
    }

    private func choice(_ value: Int) -> some View {
        let picked = value == seconds
        return Button { seconds = value } label: {
            Text(TimeLimit.name(value))
                .font(.body.weight(.semibold))
                .foregroundStyle(picked ? AnyShapeStyle(.white) : AnyShapeStyle(.primary))
                .frame(maxWidth: .infinity, minHeight: Tokens.Size.tapTargetIOS + Tokens.Space.m)
                .background(picked ? AnyShapeStyle(.tint) : AnyShapeStyle(.quaternary), in: .rect(cornerRadius: Tokens.Radius.md))
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(picked ? .isSelected : [])
    }
}
