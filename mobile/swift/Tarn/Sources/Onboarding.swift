// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// First launch, four steps on a living teal gradient: the mark, what Shield does, how much
/// Shield, and the few defaults that matter. What is chosen here applies at once, as in Settings.
struct Onboarding: View {
    @Environment(Browser.self) private var browser
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var step = 0
    @State private var level = ShieldLevel.standard
    /// The first step's button waits for the mark and title to land.
    @State private var ready = false

    private let last = 3

    var body: some View {
        ZStack {
            MeshBackdrop().ignoresSafeArea()
            VStack(spacing: 0) {
                topBar
                ZStack {
                    switch step {
                    case 0: Welcome()
                    case 1: DemoStep()
                    case 2: ShieldStep(level: $level)
                    default: DefaultsStep()
                    }
                }
                .id(step)
                .transition(.asymmetric(
                    insertion: AnyTransition.blurFade(reduceMotion: reduceMotion).animation(.easeOut(duration: 0.5).delay(0.12)),
                    removal: AnyTransition.blurFade(reduceMotion: reduceMotion).animation(.easeIn(duration: 0.28))
                ))
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                primary
            }
        }
        .foregroundStyle(.white)
        .contentShape(Rectangle())
        .gesture(
            DragGesture(minimumDistance: 24)
                .onEnded { v in
                    guard abs(v.translation.width) > abs(v.translation.height) else { return }
                    if v.translation.width < -60 { go(step + 1) } else if v.translation.width > 60 { go(step - 1) }
                }
        )
        .sensoryFeedback(.impact(weight: .light), trigger: step)
        .task {
            try? await Task.sleep(for: .milliseconds(reduceMotion ? 100 : 1900))
            withAnimation(.easeOut(duration: 0.4)) { ready = true }
        }
    }

    private var topBar: some View {
        HStack {
            Button { go(step - 1) } label: {
                Image(systemName: "chevron.left").font(.system(size: 16, weight: .semibold))
                    .frame(width: 40, height: 40)
                    .background(.white.opacity(0.14), in: Circle())
                    .contentShape(Circle())
            }
            .buttonStyle(PressStyle())
            .opacity(step > 0 ? 1 : 0)
            .disabled(step == 0)
            .accessibilityLabel("Back")
            Spacer()
            HStack(spacing: 6) {
                ForEach(0...last, id: \.self) { i in
                    Capsule()
                        .fill(.white.opacity(i == step ? 0.95 : 0.3))
                        .frame(width: i == step ? 18 : 6, height: 6)
                }
            }
            .opacity(step > 0 ? 1 : 0)
            .accessibilityElement()
            .accessibilityLabel("Step \(step + 1) of \(last + 1)")
            Spacer()
            Color.clear.frame(width: 40, height: 40)
        }
        .padding(.horizontal, 20)
        .padding(.top, 4)
        .animation(.spring(duration: 0.4, bounce: 0.2), value: step)
    }

    private var primary: some View {
        Button {
            if step < last {
                go(step + 1)
            } else {
                browser.setLevel(level)
                browser.setPref("onboarded", true)
            }
        } label: {
            Text(step == 0 ? "Get Started" : step < last ? "Continue" : "Start Browsing")
                .font(.system(size: 17, weight: .semibold))
                .foregroundStyle(.white)
                .contentTransition(.opacity)
                .frame(maxWidth: .infinity).frame(height: 56)
                .background(
                    LinearGradient(colors: [Color(red: 0.16, green: 0.58, blue: 0.55), .tarn], startPoint: .top, endPoint: .bottom),
                    in: RoundedRectangle(cornerRadius: 18, style: .continuous)
                )
                .overlay(RoundedRectangle(cornerRadius: 18, style: .continuous).strokeBorder(.white.opacity(0.18), lineWidth: 1))
                .shadow(color: .black.opacity(0.25), radius: 16, y: 8)
                .contentShape(RoundedRectangle(cornerRadius: 18, style: .continuous))
        }
        .buttonStyle(PressStyle(scale: 0.97))
        .padding(.horizontal, 24)
        .padding(.bottom, 12)
        .opacity(ready ? 1 : 0)
        .blur(radius: ready || reduceMotion ? 0 : 8)
        .disabled(!ready)
    }

    private func go(_ to: Int) {
        guard (0...last).contains(to), to != step else { return }
        withAnimation(Motion.dissolve) { step = to }
    }
}

/// Teal, ink and a little blue drifting slowly behind every step.
private struct MeshBackdrop: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        TimelineView(.animation(paused: reduceMotion)) { context in
            let t = reduceMotion ? 0 : context.date.timeIntervalSinceReferenceDate
            MeshGradient(
                width: 3, height: 3,
                points: [
                    [0, 0], [0.5, 0], [1, 0],
                    [0, drift(t, 1.3, 0.45, 0.06)], [drift(t, 0.7, 0.55, 0.12), drift(t, 2.1, 0.45, 0.1)], [1, drift(t, 2.9, 0.5, 0.08)],
                    [0, 1], [drift(t, 3.7, 0.5, 0.14), 1], [1, 1],
                ],
                colors: [
                    Color(red: 0.03, green: 0.09, blue: 0.20), Color(red: 0.04, green: 0.20, blue: 0.30), Color(red: 0.07, green: 0.34, blue: 0.40),
                    Color(red: 0.06, green: 0.30, blue: 0.42), Color(red: 0.13, green: 0.56, blue: 0.56), .tarnLight,
                    .ink, Color(red: 0.05, green: 0.16, blue: 0.30), Color(red: 0.10, green: 0.40, blue: 0.46),
                ],
                smoothsColors: true
            )
        }
    }

    private func drift(_ t: Double, _ phase: Double, _ base: Float, _ range: Float) -> Float {
        base + range * Float(sin(t * 0.35 + phase))
    }
}

/// Fades and sharpens into place a moment after its step appears.
private struct Reveal: ViewModifier {
    let delay: Double
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var shown = false

    func body(content: Content) -> some View {
        content
            .opacity(shown ? 1 : 0)
            .blur(radius: shown || reduceMotion ? 0 : 12)
            .offset(y: shown || reduceMotion ? 0 : 8)
            .onAppear {
                withAnimation(.easeOut(duration: 0.55).delay(reduceMotion ? 0 : delay)) { shown = true }
            }
    }
}

private extension View {
    func reveal(_ delay: Double) -> some View { modifier(Reveal(delay: delay)) }
}

private struct StepTitle: View {
    let title: String
    var detail: String?
    var delay = 0.15

    var body: some View {
        VStack(spacing: 10) {
            Text(title)
                .font(.system(size: 32, weight: .bold, design: .rounded))
                .tracking(-0.3)
                .multilineTextAlignment(.center)
                .fixedSize(horizontal: false, vertical: true)
                .reveal(delay)
            if let detail {
                Text(detail)
                    .font(.system(size: 16))
                    .foregroundStyle(.white.opacity(0.75))
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
                    .reveal(delay + 0.1)
            }
        }
        .padding(.horizontal, 28)
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isHeader)
    }
}

// MARK: Steps

/// The mark arrives large and blurred, settles, then rises to make room for the title.
private struct Welcome: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var phase = 0

    var body: some View {
        GeometryReader { g in
            ZStack {
                TarnMark(size: 210)
                    .scaleEffect(phase == 0 ? 1.35 : phase == 1 ? 1 : 0.5)
                    .blur(radius: phase == 0 ? 18 : 0)
                    .opacity(phase == 0 ? 0 : 1)
                    .rotationEffect(.degrees(phase == 0 ? -8 : 0))
                    .position(x: g.size.width / 2, y: phase < 2 ? g.size.height * 0.42 : g.size.height * 0.24)
                if phase == 2 {
                    VStack(spacing: 14) {
                        StepTitle(title: "The web,\nwithout the noise.", detail: "Tarn blocks ads and trackers on every site. No account, no telemetry.", delay: 0.05)
                    }
                    .position(x: g.size.width / 2, y: g.size.height * 0.58)
                }
            }
        }
        .task {
            if reduceMotion {
                phase = 2
                return
            }
            try? await Task.sleep(for: .milliseconds(150))
            withAnimation(.spring(duration: 0.6, bounce: 0.3)) { phase = 1 }
            try? await Task.sleep(for: .milliseconds(850))
            withAnimation(.spring(duration: 0.55, bounce: 0.1)) { phase = 2 }
        }
    }
}

/// A phone showing an article; Shield switches on and the ad, the banner and the cookie notice
/// fold away. The switch is live, so it can be turned back off to see the difference.
private struct DemoStep: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var on = false
    @State private var done = false

    var body: some View {
        VStack(spacing: 22) {
            ZStack {
                StepTitle(title: "Read the page,\nnot the ads.")
                    .opacity(done ? 0 : 1)
                    .blur(radius: done && !reduceMotion ? 10 : 0)
                if done {
                    Image(systemName: "checkmark")
                        .font(.system(size: 26, weight: .bold))
                        .foregroundStyle(Color.tarn)
                        .symbolEffect(.bounce, value: done)
                        .frame(width: 64, height: 64)
                        .background(.white, in: Circle())
                        .shadow(color: .black.opacity(0.2), radius: 12, y: 6)
                        .transition(.scale(scale: 0.3).combined(with: .opacity))
                        .accessibilityLabel("Ads and trackers blocked")
                }
            }
            .frame(height: 96)
            .padding(.top, 12)
            ZStack(alignment: .bottom) {
                PhoneArticle(clean: on)
                    .mask(LinearGradient(stops: [.init(color: .black, location: 0.7), .init(color: .clear, location: 1)], startPoint: .top, endPoint: .bottom))
                    .reveal(0.25)
                HStack {
                    Text("Block Ads and Trackers").font(.system(size: 16, weight: .semibold))
                    Spacer()
                    Toggle("Block Ads and Trackers", isOn: $on.animation(.spring(duration: 0.45, bounce: 0.15)))
                        .labelsHidden()
                        .tint(.tarn)
                }
                .padding(.horizontal, 18).frame(height: 60)
                .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
                .environment(\.colorScheme, .dark)
                .padding(.horizontal, 22)
                .padding(.bottom, 26)
                .reveal(0.4)
            }
            .frame(maxHeight: .infinity)
        }
        .sensoryFeedback(.success, trigger: done) { _, new in new }
        .task {
            try? await Task.sleep(for: .milliseconds(reduceMotion ? 300 : 1500))
            withAnimation(.spring(duration: 0.45, bounce: 0.15)) { on = true }
            try? await Task.sleep(for: .milliseconds(700))
            withAnimation(.spring(duration: 0.5, bounce: 0.3)) { done = true }
            try? await Task.sleep(for: .milliseconds(1600))
            withAnimation(.easeInOut(duration: 0.45)) { done = false }
        }
    }
}

/// A made-up walking magazine, drawn rather than loaded: no request leaves the device.
private struct PhoneArticle: View {
    let clean: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("9:41").font(.system(size: 12, weight: .semibold))
                Spacer()
                Image(systemName: "wifi").font(.system(size: 10, weight: .bold))
                Image(systemName: "battery.75percent").font(.system(size: 12))
            }
            .padding(.horizontal, 6)
            ad(height: 54, label: "Advertisement").folded(clean, height: 54)
            Text("FELL & WATER")
                .font(.system(size: 22, weight: .black, design: .serif)).tracking(1)
                .frame(maxWidth: .infinity)
            HStack(spacing: 14) {
                Text("Routes"); Text("Gear"); Text("Weather")
            }
            .font(.system(size: 11, weight: .medium)).foregroundStyle(.secondary)
            .frame(maxWidth: .infinity)
            Divider()
            Text("Seven mountain lakes worth the climb")
                .font(.system(size: 21, weight: .bold, design: .serif))
                .fixedSize(horizontal: false, vertical: true)
            Text("JUNE 4 · 6 MIN READ").font(.system(size: 9, weight: .semibold, design: .monospaced)).foregroundStyle(.secondary)
            Landscape().frame(height: 110).clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))
            ad(height: 40, label: "Sponsored").folded(clean, height: 40)
            Text("Start early, pack water and a layer for the summit; the light on the water rewards anyone who gets there before noon.")
                .font(.system(size: 12)).foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
            VStack(alignment: .leading, spacing: 6) {
                    Text("We value your privacy").font(.system(size: 11, weight: .bold))
                    Text("We and 312 partners use cookies to personalise ads.").font(.system(size: 10)).foregroundStyle(.secondary)
                    HStack {
                        Text("ACCEPT ALL").font(.system(size: 9, weight: .bold)).foregroundStyle(.white)
                            .padding(.horizontal, 8).padding(.vertical, 5).background(.black, in: Capsule())
                        Text("OPTIONS").font(.system(size: 9, weight: .bold)).padding(.horizontal, 8).padding(.vertical, 5)
                            .overlay(Capsule().strokeBorder(.black.opacity(0.4)))
                    }
                }
                .padding(10).frame(maxWidth: .infinity, alignment: .leading)
                .background(Color(white: 0.94), in: RoundedRectangle(cornerRadius: 8, style: .continuous))
                .folded(clean, height: 86)
            Spacer(minLength: 0)
        }
        .padding(14)
        .foregroundStyle(.black)
        .frame(width: 290, height: 470, alignment: .top)
        .clipped()
        .background(.white, in: RoundedRectangle(cornerRadius: 38, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 38, style: .continuous).strokeBorder(.black.opacity(0.85), lineWidth: 5))
        .environment(\.colorScheme, .light)
        .accessibilityHidden(true)
    }

    private func ad(height: CGFloat, label: String) -> some View {
        HStack(spacing: 8) {
            Text("AD").font(.system(size: 9, weight: .heavy)).foregroundStyle(.black)
                .padding(.horizontal, 5).padding(.vertical, 2).background(Color.yellow, in: RoundedRectangle(cornerRadius: 3))
            Text(label).font(.system(size: 11, weight: .semibold)).foregroundStyle(.white.opacity(0.85))
            Spacer()
            Image(systemName: "xmark").font(.system(size: 9, weight: .bold)).foregroundStyle(.white.opacity(0.6))
        }
        .padding(.horizontal, 10)
        .frame(height: height)
        .background(LinearGradient(colors: [Color(red: 0.55, green: 0.1, blue: 0.35), Color(red: 0.95, green: 0.45, blue: 0.2)], startPoint: .leading, endPoint: .trailing),
                    in: RoundedRectangle(cornerRadius: 6, style: .continuous))
    }
}

private extension View {
    /// Folds a block away to nothing, closing the gap it leaves in its stack.
    func folded(_ folded: Bool, height: CGFloat) -> some View {
        self
            .scaleEffect(folded ? 0.9 : 1, anchor: .top)
            .opacity(folded ? 0 : 1)
            .frame(height: folded ? 0 : height, alignment: .top)
            .clipped()
            .padding(.bottom, folded ? -10 : 0)
    }
}

/// Peaks over a lake, in the mark's colours.
private struct Landscape: View {
    var body: some View {
        ZStack(alignment: .bottom) {
            LinearGradient(colors: [Color(hex: 0xF6C9A0), Color(hex: 0x9FC7E8)], startPoint: .top, endPoint: .bottom)
            TarnMark.Peak().fill(Color(hex: 0x3D5A8A)).frame(width: 190, height: 150).offset(x: -60, y: 50)
            TarnMark.Peak().fill(Color(hex: 0x2457C9)).frame(width: 220, height: 170).offset(x: 50, y: 60)
            Rectangle().fill(LinearGradient(colors: [Color(hex: 0x9FE3FF), Color(hex: 0x3B9AE6)], startPoint: .top, endPoint: .bottom)).frame(height: 26)
        }
    }
}

private struct ShieldStep: View {
    @Binding var level: ShieldLevel

    var body: some View {
        VStack(spacing: 26) {
            StepTitle(title: "Choose your Shield", detail: "It applies to every site. Change it for one site from the page menu.")
                .padding(.top, 20)
            VStack(spacing: 10) {
                ForEach(Array(ShieldLevel.allCases.enumerated()), id: \.element) { i, l in
                    option(l).reveal(0.25 + Double(i) * 0.05)
                }
            }
            .padding(.horizontal, 20)
            Spacer(minLength: 0)
        }
        .sensoryFeedback(.selection, trigger: level)
    }

    private func option(_ l: ShieldLevel) -> some View {
        let on = level == l
        return Button {
            withAnimation(.spring(duration: 0.35, bounce: 0.25)) { level = l }
        } label: {
            HStack(alignment: .center, spacing: 14) {
                IconBadge(symbol: l.symbol, tint: l.tint, size: 40)
                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 8) {
                        Text(l.title).font(.system(size: 17, weight: .semibold))
                        if l == .standard {
                            Text("Default").font(.system(size: 11, weight: .semibold)).foregroundStyle(.secondary)
                                .padding(.horizontal, 7).frame(height: 18)
                                .background(.black.opacity(0.06), in: Capsule())
                        }
                    }
                    Text(l.summary).font(.system(size: 14)).foregroundStyle(.secondary)
                        .multilineTextAlignment(.leading)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Spacer(minLength: 8)
                ZStack {
                    Circle().strokeBorder(.black.opacity(on ? 0 : 0.18), lineWidth: 1.5)
                    if on {
                        Circle().fill(Color.tarn)
                        Image(systemName: "checkmark").font(.system(size: 11, weight: .bold)).foregroundStyle(.white)
                            .transition(.scale.combined(with: .opacity))
                    }
                }
                .frame(width: 24, height: 24)
            }
            .foregroundStyle(.black)
            .padding(14)
            .background(.white.opacity(on ? 0.97 : 0.8), in: RoundedRectangle(cornerRadius: Metric.largeRadius, style: .continuous))
            .overlay(RoundedRectangle(cornerRadius: Metric.largeRadius, style: .continuous).strokeBorder(on ? Color.tarn : .clear, lineWidth: 2))
            .scaleEffect(on ? 1 : 0.98)
            .contentShape(RoundedRectangle(cornerRadius: Metric.largeRadius, style: .continuous))
        }
        .buttonStyle(PressStyle(scale: 0.97))
        .environment(\.colorScheme, .light)
        .accessibilityAddTraits(on ? .isSelected : [])
    }
}

extension ShieldLevel {
    var tint: Color {
        switch self {
        case .standard: .tarn
        case .strict: .blue
        case .lockdown: .orange
        }
    }
}

private struct DefaultsStep: View {
    @Environment(Browser.self) private var browser

    var body: some View {
        let s = browser.settings
        VStack(spacing: 26) {
            StepTitle(title: "A few defaults", detail: "Change any of them later in Settings.")
                .padding(.top, 20)
            VStack(spacing: 10) {
                card {
                    HStack(spacing: 12) {
                        IconBadge(symbol: "magnifyingglass", tint: .orange)
                        Text("Search Engine").font(.system(size: 16, weight: .medium))
                        Spacer()
                        Menu {
                            Picker("Search Engine", selection: Binding(get: { s.engine }, set: { browser.setEngine($0) })) {
                                ForEach(Array(s.engines.enumerated()), id: \.offset) { i, name in Text(name).tag(i) }
                            }
                        } label: {
                            HStack(spacing: 5) {
                                Text(s.engines.indices.contains(s.engine) ? s.engines[s.engine] : "Default")
                                Image(systemName: "chevron.up.chevron.down").font(.system(size: 11, weight: .semibold))
                            }
                            .font(.system(size: 16))
                            .foregroundStyle(.secondary)
                        }
                    }
                    .padding(.horizontal, 12).frame(height: Metric.row)
                }
                .reveal(0.25)
                card {
                    ToggleRow(title: "Keep History", detail: "Stays on this device. The private space keeps none.", symbol: "clock.fill", tint: .purple,
                              isOn: Binding(get: { s.keepHistory }, set: { browser.setPref("keep_history", $0) }))
                    RowDivider(inset: 53)
                    ToggleRow(title: "Update Filter Lists", detail: "Checked once a day from GitHub Releases and verified before use.",
                              symbol: "arrow.triangle.2.circlepath", tint: .green,
                              isOn: Binding(get: { s.filterUpdates }, set: { browser.setPref("filter_updates", $0) }))
                }
                .reveal(0.3)
            }
            .padding(.horizontal, 20)
            Label("Tarn sends no telemetry and has no accounts.", systemImage: "lock.fill")
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(.white.opacity(0.75))
                .reveal(0.4)
            Spacer(minLength: 0)
        }
    }

    private func card<Content: View>(@ViewBuilder _ content: () -> Content) -> some View {
        VStack(spacing: 0) { content() }
            .foregroundStyle(.black)
            .background(.white.opacity(0.92), in: RoundedRectangle(cornerRadius: Metric.largeRadius, style: .continuous))
            .environment(\.colorScheme, .light)
    }
}
