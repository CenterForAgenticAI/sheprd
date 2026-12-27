import SheprdRemoteCore
import SwiftUI

/// A video at rest: a frame of it under its name and length, played by a
/// tap. While the frame loads, or without one, it stands on a plain fill.
struct VideoPosterCard: View {
    let title: String
    var detail: String?
    var size: Int64?
    var image: UIImage?
    var length: Double?
    /// Whether a tap is being answered.
    var opening = false
    var problem: String?
    let play: () -> Void

    @ScaledMetric(relativeTo: .title) private var disc: CGFloat = 60

    var body: some View {
        Button(action: play) {
            Rectangle().fill(.black)
                .aspectRatio(VideoCardShape.ratio(image?.size), contentMode: .fit)
                .overlay {
                    if let image {
                        Image(uiImage: image).resizable().scaledToFit()
                    } else {
                        Rectangle().fill(Color(.secondarySystemFill))
                    }
                }
                .overlay {
                    Group {
                        if opening {
                            ProgressView().controlSize(.large).tint(.white)
                        } else {
                            Image(systemName: problem == nil ? "play.fill" : "arrow.clockwise").font(.title2.weight(.semibold))
                        }
                    }
                    .foregroundStyle(.white)
                    .frame(width: disc, height: disc)
                    .background(.black.opacity(0.55), in: .circle)
                    .overlay { Circle().strokeBorder(.white.opacity(0.25), lineWidth: 0.5) }
                }
                .overlay(alignment: .bottom) { caption }
                .overlay(alignment: .topTrailing) {
                    if let length, length > 0 {
                        Text(VideoTime.text(length)).font(.footnote.weight(.semibold).monospacedDigit())
                            .foregroundStyle(.white)
                            .padding(.horizontal, Tokens.Space.s).padding(.vertical, Tokens.Space.xxs)
                            .background(.black.opacity(0.65), in: .rect(cornerRadius: Tokens.Radius.xs))
                            .padding(Tokens.Space.m)
                    }
                }
                .clipShape(.rect(cornerRadius: Tokens.Radius.sm))
                .contentShape(.rect(cornerRadius: Tokens.Radius.sm))
        }
        .buttonStyle(.plain)
        .disabled(opening)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Video, \(title)")
        .accessibilityValue([problem, length.map(VideoTime.text), line].compactMap { $0 }.joined(separator: ", "))
        .accessibilityHint(problem == nil ? "Plays it here" : "Tries again")
        .accessibilityAddTraits(.isButton)
    }

    private var line: String? {
        let parts = [detail, size.map { $0.formatted(.byteCount(style: .file)) }].compactMap { $0 }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private var caption: some View {
        VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
            Text(title).font(.subheadline.weight(.semibold)).foregroundStyle(.white).lineLimit(1)
            if let second = problem ?? line {
                Text(second).font(.footnote).foregroundStyle(.white.opacity(0.8)).lineLimit(problem == nil ? 1 : 2)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, Tokens.Space.l).padding(.bottom, Tokens.Space.m).padding(.top, Tokens.Space.xxxl)
        .background(LinearGradient(colors: [.clear, .black.opacity(0.8)], startPoint: .top, endPoint: .bottom))
    }
}

/// A video playing in place: its picture over a bar to move along it, pause,
/// its name and position, and a button for the full screen.
struct VideoPlayerCard<Picture: View>: View {
    let title: String
    let ratio: CGFloat
    let seconds: Double
    let length: Double
    let playing: Bool
    var waiting = false
    var problem: String?
    let toggle: () -> Void
    let scrub: @MainActor @Sendable (Double) -> Void
    let scrubbing: (Bool) -> Void
    let expand: () -> Void
    @ViewBuilder let picture: Picture

    var body: some View {
        VStack(spacing: 0) {
            Color.black
                .aspectRatio(ratio, contentMode: .fit)
                .overlay { picture }
                .overlay {
                    if waiting, problem == nil { ProgressView().controlSize(.large).tint(.white) }
                }
                .contentShape(.rect)
                .onTapGesture(perform: toggle)
                .accessibilityHidden(true)
            VStack(spacing: Tokens.Space.xs) {
                Slider(value: Binding(get: { min(seconds, max(length, 0.1)) }, set: scrub), in: 0...max(length, 0.1)) {
                    Text("Position")
                } onEditingChanged: { scrubbing($0) }
                    .sliderThumbVisibility(.hidden)
                    .disabled(length <= 0)
                    .accessibilityValue("\(VideoTime.text(seconds)) of \(VideoTime.text(length))")
                HStack(spacing: Tokens.Space.m) {
                    circle(playing ? "pause.fill" : "play.fill", label: playing ? "Pause" : "Play", action: toggle)
                        .disabled(problem != nil)
                    VStack(alignment: .leading, spacing: Tokens.Space.xxs) {
                        Text(title).font(.subheadline.weight(.semibold)).lineLimit(1)
                        Text(problem ?? position).font(.footnote.monospacedDigit()).foregroundStyle(.secondary)
                            .lineLimit(problem == nil ? 1 : 3)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    circle("arrow.up.left.and.arrow.down.right", label: "Full Screen", action: expand)
                        .disabled(problem != nil)
                }
            }
            .padding(.horizontal, Tokens.Space.l).padding(.vertical, Tokens.Space.s)
        }
        .background(Color(.secondarySystemBackground))
        .clipShape(.rect(cornerRadius: Tokens.Radius.sm))
    }

    private var position: String {
        length > 0 ? String(localized: "\(VideoTime.text(seconds)) of \(VideoTime.text(length))") : String(localized: "Loading video…")
    }

    private func circle(_ symbol: String, label: LocalizedStringKey, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.subheadline.weight(.bold)).foregroundStyle(.primary)
                .frame(width: Tokens.Size.iconCircle, height: Tokens.Size.iconCircle)
                .background(Color(.tertiarySystemFill), in: .circle)
                .frame(width: Tokens.Size.tapTargetIOS, height: Tokens.Size.tapTargetIOS)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(label)
    }
}

/// How tall a video stands in a chat for its width.
enum VideoCardShape {
    /// Wide as it is, until it is known as most are, and no taller than a
    /// little over its width: a phone's recording keeps bars at its sides.
    static func ratio(_ size: CGSize?) -> CGFloat {
        guard let size, size.width > 0, size.height > 0 else { return 16 / 9 }
        return min(max(size.width / size.height, 0.9), 3)
    }
}
