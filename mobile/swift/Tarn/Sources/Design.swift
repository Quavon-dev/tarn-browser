// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// The one set of sizes every screen uses, so surfaces line up across the app.
enum Metric {
    /// Side margin of sheets, the panel's content and the start page.
    static let margin: CGFloat = 20
    /// Height of every floating control: tab stack, +, ⌃, the switcher's buttons.
    static let control: CGFloat = 48
    /// Height of a row inside a surface.
    static let row: CGFloat = 52
    /// Rows, tiles, fields and cards inside a surface.
    static let radius: CGFloat = 14
    /// Large cards: tab cards, onboarding choices.
    static let largeRadius: CGFloat = 22
    /// Surfaces that float over the page: the panel and sheets.
    static let surfaceRadius: CGFloat = 32
}

extension Color {
    /// The quiet fill of a control on any surface, light or dark.
    static let controlFill = Color.primary.opacity(0.065)
    /// What a chosen option sits on; its content takes Tarn's teal.
    static let selectedFill = Color.tarn.opacity(0.16)
}

/// A floating control on glass: a circle, or a capsule when wider than tall.
struct FloatingIcon: View {
    let symbol: String
    var width: CGFloat = Metric.control

    var body: some View {
        Image(systemName: symbol)
            .font(.system(size: 18, weight: .semibold))
            .foregroundStyle(.primary)
            .frame(width: width, height: Metric.control)
            .contentShape(Capsule())
            .glass(Capsule())
    }
}

/// Rows grouped on one rounded fill, divided by hairlines.
struct RowGroup<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) { content }
            .background(Color.controlFill, in: RoundedRectangle(cornerRadius: Metric.radius, style: .continuous))
    }
}

struct RowDivider: View {
    var inset: CGFloat = 16

    var body: some View {
        Rectangle().fill(.primary.opacity(0.08)).frame(height: 0.5).padding(.leading, inset)
    }
}

/// A section's title above its rows.
struct SectionTitle<Accessory: View>: View {
    let text: String
    let accessory: Accessory

    init(_ text: String, @ViewBuilder accessory: () -> Accessory = { EmptyView() }) {
        self.text = text
        self.accessory = accessory()
    }

    var body: some View {
        HStack {
            Text(text).font(.system(size: 13, weight: .semibold)).foregroundStyle(.secondary)
            Spacer(minLength: 8)
            accessory
        }
        .padding(.horizontal, 4)
    }
}

/// A row that leads somewhere: its symbol on a small colourful square, its title, a chevron.
struct ActionRow: View {
    let title: String
    let symbol: String
    var tint: Color = .gray
    var value: String?

    var body: some View {
        HStack(spacing: 12) {
            IconBadge(symbol: symbol, tint: tint)
            Text(title).font(.system(size: 16, weight: .medium)).lineLimit(1)
            Spacer(minLength: 8)
            if let value { Text(value).font(.system(size: 15)).foregroundStyle(.secondary).lineLimit(1) }
            Image(systemName: "chevron.right").font(.system(size: 13, weight: .semibold)).foregroundStyle(.tertiary)
        }
        .padding(.horizontal, 12).frame(height: Metric.row)
        .contentShape(Rectangle())
    }
}

/// A switch row with an optional badge before and an optional line under its title.
struct ToggleRow: View {
    let title: String
    var detail: String?
    var symbol: String?
    var tint: Color = .gray
    @Binding var isOn: Bool

    var body: some View {
        Toggle(isOn: $isOn) {
            HStack(spacing: 12) {
                if let symbol { IconBadge(symbol: symbol, tint: tint) }
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(.system(size: 16, weight: .medium))
                    if let detail {
                        Text(detail).font(.system(size: 13)).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        }
        .tint(.green)
        .padding(.leading, symbol == nil ? 16 : 12).padding(.trailing, 16).padding(.vertical, 10)
        .frame(minHeight: Metric.row)
        .sensoryFeedback(.selection, trigger: isOn)
    }
}

/// The grey capsule that closes a sheet, top right.
struct DoneButton: View {
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text("Done").font(.system(size: 15, weight: .semibold)).foregroundStyle(.primary)
                .padding(.horizontal, 14).frame(height: 32)
                .background(Color.primary.opacity(0.1), in: Capsule())
                .contentShape(Capsule())
        }
        .buttonStyle(PressStyle())
    }
}

/// Presses sink a little, as system controls do, with a soft tap under the finger.
struct PressStyle: ButtonStyle {
    var scale: CGFloat = 0.94

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .scaleEffect(configuration.isPressed ? scale : 1)
            .opacity(configuration.isPressed ? 0.85 : 1)
            .animation(Motion.press, value: configuration.isPressed)
            .sensoryFeedback(.impact(flexibility: .soft, intensity: 0.6), trigger: configuration.isPressed) { _, down in down }
    }
}

/// The app's few curves, so screens move alike. Timings follow the reference recording.
enum Motion {
    static let press = Animation.spring(duration: 0.22, bounce: 0.35)
    /// Panels and overlays that rise from the bottom controls.
    static let present = Animation.spring(duration: 0.42, bounce: 0.18)
    static let dismiss = Animation.spring(duration: 0.34, bounce: 0)
    /// A page shrinking into its card and growing back.
    static let hero = Animation.spring(duration: 0.44, bounce: 0.12)
    /// Onboarding steps: out over ~0.3 s, in over ~0.5 s.
    static let dissolve = Animation.easeOut(duration: 0.5)
}

/// Fades with a blur instead of sliding, as Arc's steps and titles do. Reduce Motion keeps the fade.
struct BlurFade: ViewModifier {
    let active: Bool
    var radius: CGFloat = 14

    func body(content: Content) -> some View {
        content
            .blur(radius: active ? radius : 0)
            .opacity(active ? 0 : 1)
            .scaleEffect(active ? 0.97 : 1)
    }
}

extension AnyTransition {
    static func blurFade(reduceMotion: Bool) -> AnyTransition {
        reduceMotion ? .opacity : .modifier(active: BlurFade(active: true), identity: BlurFade(active: false))
    }
}

/// A settings row's symbol, white on a small colourful square.
struct IconBadge: View {
    let symbol: String
    let tint: Color
    var size: CGFloat = 29

    var body: some View {
        Image(systemName: symbol)
            .font(.system(size: size * 0.5, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(tint.gradient, in: RoundedRectangle(cornerRadius: size * 0.27, style: .continuous))
    }
}

/// Tarn's mark from `crates/ui/brand/mark.svg`: the peak over its tarn, drawn with a white rim as
/// a sticker.
struct TarnMark: View {
    var size: CGFloat = 120

    var body: some View {
        ZStack {
            Peak().fill(.white).stroke(.white, style: StrokeStyle(lineWidth: size * 0.1, lineJoin: .round))
                .shadow(color: .black.opacity(0.25), radius: size * 0.08, y: size * 0.04)
            Peak().fill(LinearGradient(colors: [Color(hex: 0x5AA8F0), Color(hex: 0x2457C9), Color(hex: 0x13286E)],
                                       startPoint: UnitPoint(x: 0.15, y: 0), endPoint: UnitPoint(x: 0.85, y: 1)))
            Water().fill(LinearGradient(colors: [Color(hex: 0x9FE3FF), Color(hex: 0x3B9AE6)], startPoint: .top, endPoint: .bottom))
                .clipShape(Peak())
            Wave().stroke(.white, lineWidth: size * 0.03).clipShape(Peak())
        }
        .frame(width: size, height: size * 0.86)
        .accessibilityHidden(true)
    }

    /// The SVG's 100-unit box, cropped to the peak's bounds (x 20…80, y 21…72).
    private static func map(_ r: CGRect) -> (CGFloat, CGFloat) -> CGPoint {
        let s = min(r.width / 60, r.height / 51.6)
        let ox = r.midX - 30 * s, oy = r.midY - 25.8 * s
        return { x, y in CGPoint(x: ox + (x - 20) * s, y: oy + (y - 21) * s) }
    }

    struct Peak: Shape {
        func path(in r: CGRect) -> Path {
            let p = TarnMark.map(r)
            var path = Path()
            path.move(to: p(50, 21))
            path.addCurve(to: p(57.6, 26.4), control1: p(53.4, 21), control2: p(55.6, 23.2))
            path.addLine(to: p(79, 63.2))
            path.addCurve(to: p(74, 71.8), control1: p(81.4, 67), control2: p(78.5, 71.8))
            path.addCurve(to: p(62, 67.6), control1: p(68, 71.8), control2: p(68, 67.6))
            path.addCurve(to: p(50, 71.8), control1: p(56, 67.6), control2: p(56, 71.8))
            path.addCurve(to: p(38, 67.6), control1: p(44, 71.8), control2: p(44, 67.6))
            path.addCurve(to: p(26, 71.8), control1: p(32, 67.6), control2: p(32, 71.8))
            path.addCurve(to: p(21, 63.2), control1: p(21.5, 71.8), control2: p(18.6, 67))
            path.addLine(to: p(42.4, 26.4))
            path.addCurve(to: p(50, 21), control1: p(44.4, 23.2), control2: p(46.6, 21))
            path.closeSubpath()
            return path
        }
    }

    private static func wave(_ p: (CGFloat, CGFloat) -> CGPoint, into path: inout Path) {
        path.move(to: p(2, 61.8))
        var x: CGFloat = 2
        var up = true
        while x < 98 {
            let y0: CGFloat = up ? 61.8 : 57.6, y1: CGFloat = up ? 57.6 : 61.8
            path.addCurve(to: p(x + 12, y1), control1: p(x + 6, y0), control2: p(x + 6, y1))
            x += 12
            up.toggle()
        }
    }

    struct Water: Shape {
        func path(in r: CGRect) -> Path {
            let p = TarnMark.map(r)
            var path = Path()
            TarnMark.wave(p, into: &path)
            path.addLine(to: p(98, 82))
            path.addLine(to: p(2, 82))
            path.closeSubpath()
            return path
        }
    }

    struct Wave: Shape {
        func path(in r: CGRect) -> Path {
            var path = Path()
            TarnMark.wave(TarnMark.map(r), into: &path)
            return path
        }
    }
}

extension Color {
    init(hex: UInt32) {
        self.init(red: Double((hex >> 16) & 0xFF) / 255, green: Double((hex >> 8) & 0xFF) / 255, blue: Double(hex & 0xFF) / 255)
    }

    /// Onboarding's deep ink and the lighter teal the gradient blooms into.
    static let ink = Color(red: 0.02, green: 0.06, blue: 0.09)
    static let tarnLight = Color(red: 0.36, green: 0.84, blue: 0.76)
}

extension View {
    /// Fades a horizontal strip's content out at both edges instead of cutting it off.
    func edgeFade(_ width: CGFloat = 16) -> some View {
        mask {
            HStack(spacing: 0) {
                LinearGradient(colors: [.clear, .black], startPoint: .leading, endPoint: .trailing).frame(width: width)
                Rectangle()
                LinearGradient(colors: [.black, .clear], startPoint: .leading, endPoint: .trailing).frame(width: width)
            }
        }
    }
}
