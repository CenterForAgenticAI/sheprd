import SwiftUI

// Opening the chat you are reading on the phone in Sheprd on a computer
// you are near. Presence already knows which paired computers are close
// (Bluetooth, RSSI with hysteresis) and whether each is in use, so the
// phone can rank them. The chat lives on one computer (Studio, at the
// office); a nearby Mac shows it when it reaches Studio as a host.
//
// Now: today's chat bar. A: a bar button that appears when a computer is
// near; one tap opens on the closest in-use one, holding shows the rest.
// B: a Handoff-style capsule over the composer naming the computer you
// are at. C: an AirPlay-style picker sheet listing every nearby computer.
// D: it simply follows you, with an undo banner and a setting.
// State 0 is the resting screen; state 1 shows the choice or the result.

struct NearbyMac: Identifiable {
    let id: String
    let symbol: String
    /// 0...3 signal bars from presence's RSSI.
    let bars: Int
    let status: String
    /// Why it cannot show the chat, when it cannot.
    var blocked: String? = nil
    var inUse = false
}

enum NearbySample {
    static let host = "Studio"
    static let macs: [NearbyMac] = [
        NearbyMac(id: "MacBook Pro", symbol: "laptopcomputer", bars: 3, status: "In use · right here", inUse: true),
        NearbyMac(id: "iMac", symbol: "desktopcomputer", bars: 2, status: "Idle 12 min · same room"),
        NearbyMac(id: "mini-2", symbol: "macmini", bars: 1, status: "No display", blocked: "Runs headless"),
    ]
    static var best: NearbyMac { macs[0] }
}

// MARK: - Shared chrome

private struct NearbyChrome<Accessory: View>: View {
    /// The bar's open-nearby button, in A and C.
    var button = false
    @ViewBuilder var accessory: Accessory

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    Text("Fix presence hysteresis on the iMac")
                        .font(.title3.weight(.semibold))
                    VStack(alignment: .leading, spacing: 8) {
                        Text("Can you make the near/away decision less jumpy? It flips when I lean back.")
                            .padding(12)
                            .background(.tint.opacity(0.18), in: .rect(cornerRadius: 16))
                            .frame(maxWidth: .infinity, alignment: .trailing)
                        Text("The phone decides near from one RSSI reading every 10 s. I'll average the last four readings and widen the hysteresis band from 4 to 8 dB, then add a test that leans back.")
                        ForEach(NearbySteps.all) { step in
                            HStack(spacing: 8) {
                                Image(systemName: step.done ? "checkmark.circle.fill" : "circle.dotted")
                                    .foregroundStyle(step.done ? AnyShapeStyle(.green) : AnyShapeStyle(.secondary))
                                Text(step.text).font(.subheadline.monospaced()).lineLimit(1)
                            }
                        }
                    }
                }
                .padding(.horizontal, 20)
                .padding(.top, 10)
            }
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .topBarLeading) {
                    HStack(spacing: 5) {
                        Image(systemName: "square.stack.3d.up").foregroundStyle(.tint)
                        Text("herdr-gpui").font(.subheadline.weight(.semibold)).fixedSize()
                    }
                }
                ToolbarItem(placement: .principal) { EmptyView() }
                if button {
                    ToolbarItem(placement: .topBarTrailing) {
                        Image(systemName: "macbook.and.iphone")
                            .symbolRenderingMode(.hierarchical)
                            .foregroundStyle(.tint)
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Image(systemName: "apple.terminal")
                }
                ToolbarItem(placement: .topBarTrailing) {
                    ContextRing(fraction: 0.42)
                }
            }
            .safeAreaInset(edge: .bottom) {
                VStack(spacing: 8) {
                    accessory
                    Composer()
                }
            }
        }
    }
}

private struct NearbySteps: Identifiable {
    let id = UUID()
    let text: String
    let done: Bool

    static let all = [
        NearbySteps(text: "Read PresenceCentral.swift", done: true),
        NearbySteps(text: "Edit Presence.Nearness", done: true),
        NearbySteps(text: "swift test --filter Nearness", done: false),
    ]
}

/// Three bars, like Wi-Fi, from presence's signal reading.
struct SignalBars: View {
    let bars: Int

    var body: some View {
        HStack(alignment: .bottom, spacing: 2) {
            ForEach(1...3, id: \.self) { level in
                Capsule()
                    .fill(level <= bars ? AnyShapeStyle(.tint) : AnyShapeStyle(.quaternary))
                    .frame(width: 3, height: CGFloat(4 + level * 3))
            }
        }
        .frame(height: 13, alignment: .bottom)
        .accessibilityLabel("\(bars) of 3 bars")
    }
}

/// A computer's symbol with a small green dot when it is in use.
private struct MacIcon: View {
    let mac: NearbyMac
    var size: CGFloat = 34

    var body: some View {
        Image(systemName: mac.symbol)
            .font(.system(size: size * 0.45, weight: .medium))
            .foregroundStyle(mac.blocked == nil ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
            .frame(width: size, height: size)
            .background(.fill.tertiary, in: .rect(cornerRadius: size * 0.28))
            .overlay(alignment: .bottomTrailing) {
                if mac.inUse {
                    Circle().fill(.green).frame(width: 10, height: 10)
                        .overlay(Circle().stroke(Color(.systemBackground), lineWidth: 2))
                        .offset(x: 3, y: 3)
                }
            }
    }
}

/// Today's bar, for comparison.
struct OpenNearbyNow: View {
    var body: some View {
        NearbyChrome { EmptyView() }
    }
}

// MARK: - A: bar button

/// A `macbook.and.iphone` button joins the bar only while a computer is
/// near. Tap opens on the closest in-use computer; hold lists them all.
struct OpenNearbyButton: View {
    var state: Int

    var body: some View {
        NearbyChrome(button: true) { EmptyView() }
        .overlay(alignment: .topTrailing) {
            if state == 1 { menu.padding(.top, 58).padding(.trailing, 12) }
        }
        .overlay(alignment: .topTrailing) {
            if state == 0 { hint.padding(.top, 60).padding(.trailing, 12) }
        }
    }

    private var hint: some View {
        Label("Tap to open on MacBook Pro · hold for more", systemImage: "hand.tap")
            .font(.footnote)
            .foregroundStyle(.secondary)
            .padding(.horizontal, 14).padding(.vertical, 8)
            .glassEffect(.regular, in: .capsule)
    }

    /// The hold menu, drawn so the screenshot shows it open.
    private var menu: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Open in Sheprd on")
                .font(.footnote).foregroundStyle(.secondary)
                .padding(.horizontal, 16).padding(.top, 12).padding(.bottom, 6)
            ForEach(NearbySample.macs) { mac in
                Divider()
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(mac.id).font(.body)
                        Text(mac.blocked ?? mac.status).font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer(minLength: 16)
                    SignalBars(bars: mac.bars)
                    Image(systemName: mac.symbol).frame(width: 24)
                }
                .foregroundStyle(mac.blocked == nil ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
                .padding(.horizontal, 16).padding(.vertical, 10)
            }
            Divider().padding(.vertical, 4)
            Label("Open on Studio once I'm there", systemImage: "clock.arrow.circlepath")
                .padding(.horizontal, 16).padding(.vertical, 10)
        }
        .frame(width: 320)
        .glassEffect(.regular, in: .rect(cornerRadius: 22))
        .shadow(color: .black.opacity(0.25), radius: 24, y: 10)
    }
}

// MARK: - B: Handoff capsule

/// A capsule over the composer, like Handoff's dock icon, naming the
/// computer you are at. State 1 is after the tap: the chat is in front on
/// the Mac, and the capsule offers the next-closest computer instead.
struct OpenNearbyCapsule: View {
    var state: Int

    var body: some View {
        NearbyChrome {
            if state == 0 { offer } else { opened }
        }
    }

    private var offer: some View {
        HStack(spacing: 12) {
            MacIcon(mac: NearbySample.best, size: 30)
            VStack(alignment: .leading, spacing: 0) {
                Text("You're at MacBook Pro").font(.subheadline.weight(.semibold))
                Text("Keep going there, the phone stays in sync").font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            Image(systemName: "chevron.up.chevron.down").font(.caption.weight(.semibold))
                .frame(width: 28, height: 28)
                .foregroundStyle(.secondary)
            Button("Open") {}
                .buttonStyle(.glassProminent)
                .font(.subheadline.weight(.semibold))
        }
        .padding(.leading, 10).padding(.trailing, 8).padding(.vertical, 8)
        .glassEffect(.regular, in: .capsule)
        .padding(.horizontal, 16)
    }

    private var opened: some View {
        HStack(spacing: 10) {
            Image(systemName: "checkmark.circle.fill").foregroundStyle(.green).font(.title3)
            VStack(alignment: .leading, spacing: 0) {
                Text("Showing on MacBook Pro").font(.subheadline.weight(.semibold))
                Text("Sheprd came to the front, chat focused").font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            Button {} label: {
                Label("iMac", systemImage: "desktopcomputer").font(.subheadline)
            }
            .buttonStyle(.glass)
        }
        .padding(.leading, 14).padding(.trailing, 8).padding(.vertical, 8)
        .glassEffect(.regular, in: .capsule)
        .padding(.horizontal, 16)
    }
}

// MARK: - C: AirPlay-style picker

/// The bar's button opens a sheet listing every nearby computer by signal,
/// like the AirPlay picker. State 1: MacBook Pro shows the chat, and a
/// second computer can be added, for a desk with two Macs.
struct OpenNearbySheet: View {
    var state: Int

    var body: some View {
        NearbyChrome(button: true) { EmptyView() }
        .overlay {
            Color.black.opacity(0.3).ignoresSafeArea()
        }
        .overlay(alignment: .bottom) { sheet }
    }

    private var sheet: some View {
        VStack(alignment: .leading, spacing: 0) {
            Capsule().fill(.tertiary).frame(width: 36, height: 5)
                .frame(maxWidth: .infinity).padding(.top, 8)
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("Open on a Computer").font(.title3.weight(.bold))
                    Text("This chat runs on Studio. Computers near you that reach it:")
                        .font(.subheadline).foregroundStyle(.secondary)
                }
                Spacer()
                Image(systemName: "xmark").font(.body.weight(.semibold))
                    .frame(width: 34, height: 34)
                    .glassEffect(.regular, in: .circle)
            }
            .padding(.horizontal, 20).padding(.top, 12).padding(.bottom, 14)
            VStack(spacing: 0) {
                ForEach(Array(NearbySample.macs.enumerated()), id: \.offset) { index, mac in
                    if index > 0 { Divider().padding(.leading, 66) }
                    row(mac, showing: state == 1 && index == 0)
                }
            }
            .background(.fill.quinary, in: .rect(cornerRadius: 20))
            .padding(.horizontal, 16)
            Toggle(isOn: .constant(true)) {
                VStack(alignment: .leading, spacing: 1) {
                    Text("Bring Sheprd to the front")
                    Text("Off: open it as a tab without taking focus").font(.caption).foregroundStyle(.secondary)
                }
            }
            .padding(.horizontal, 20).padding(.vertical, 14)
            .background(.fill.quinary, in: .rect(cornerRadius: 20))
            .padding(.horizontal, 16).padding(.top, 12)
            Text("Signal comes from presence over Bluetooth. Studio's own screen is listed when you are near it.")
                .font(.footnote).foregroundStyle(.secondary)
                .padding(.horizontal, 24).padding(.top, 10).padding(.bottom, 34)
        }
        .background(Color(.secondarySystemBackground), in: UnevenRoundedRectangle(topLeadingRadius: 34, topTrailingRadius: 34))
        .ignoresSafeArea(edges: .bottom)
    }

    private func row(_ mac: NearbyMac, showing: Bool) -> some View {
        HStack(spacing: 14) {
            MacIcon(mac: mac)
            VStack(alignment: .leading, spacing: 2) {
                Text(mac.id).font(.body.weight(.medium))
                if showing {
                    Label("Showing this chat", systemImage: "checkmark").font(.caption).foregroundStyle(.green)
                } else {
                    Text(mac.blocked.map { "\(mac.status) · \($0)" } ?? mac.status)
                        .font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer()
            SignalBars(bars: mac.bars)
            if mac.blocked == nil {
                Image(systemName: showing ? "checkmark.circle.fill" : "circle")
                    .font(.title2)
                    .foregroundStyle(showing ? AnyShapeStyle(.tint) : AnyShapeStyle(.tertiary))
            } else {
                Image(systemName: "nosign").font(.title3).foregroundStyle(.tertiary)
            }
        }
        .opacity(mac.blocked == nil ? 1 : 0.55)
        .padding(.horizontal, 16).padding(.vertical, 12)
    }
}

// MARK: - D: follows you

/// Nothing to press: when you come near a computer in use while a chat is
/// open on the phone, Sheprd there opens it. A banner says so, with Undo.
/// State 1 is its setting on the computer's page.
struct OpenNearbyFollow: View {
    var state: Int

    var body: some View {
        if state == 0 {
            NearbyChrome { EmptyView() }
                .overlay(alignment: .top) { banner.padding(.top, 2) }
        } else {
            settings
        }
    }

    private var banner: some View {
        HStack(spacing: 12) {
            MacIcon(mac: NearbySample.best, size: 36)
            VStack(alignment: .leading, spacing: 1) {
                Text("Opened on MacBook Pro").font(.subheadline.weight(.semibold))
                Text("You sat down at it with this chat open").font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 8)
            Button("Undo") {}.buttonStyle(.glass).font(.subheadline.weight(.semibold))
        }
        .padding(.leading, 12).padding(.trailing, 8).padding(.vertical, 8)
        .glassEffect(.regular, in: .capsule)
        .padding(.horizontal, 12)
    }

    private var settings: some View {
        NavigationStack {
            Form {
                Section {
                    Picker("Open Chats There", selection: .constant(1)) {
                        Text("Never").tag(0)
                        Text("Offer").tag(1)
                        Text("Automatically").tag(2)
                    }
                    .pickerStyle(.segmented)
                    .listRowBackground(Color.clear)
                    .listRowInsets(EdgeInsets())
                } header: {
                    Text("When you're at a computer")
                } footer: {
                    Text("Offer shows a capsule over the composer. Automatically opens the chat on your screen there when you come near and use it, at most once per chat.")
                }
                Section("Computers") {
                    ForEach(NearbySample.macs) { mac in
                        HStack(spacing: 12) {
                            MacIcon(mac: mac, size: 30)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(mac.id)
                                Text(mac.blocked ?? mac.status).font(.caption).foregroundStyle(.secondary)
                            }
                            Spacer()
                            Toggle("", isOn: .constant(mac.blocked == nil)).labelsHidden()
                                .disabled(mac.blocked != nil)
                        }
                    }
                }
                Section {
                    Toggle("Only when it's in use", isOn: .constant(true))
                    Toggle("Bring Sheprd to the front", isOn: .constant(true))
                } footer: {
                    Text("In use means input in the last few minutes, the same signal that holds phone alerts at your desk.")
                }
            }
            .navigationTitle("Open Nearby")
            .navigationBarTitleDisplayMode(.inline)
        }
    }
}
