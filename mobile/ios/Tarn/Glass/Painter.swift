// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// Draws the shapes the core lists for a moment, again every `every` milliseconds while they move.
struct Painter: View {
    let ground: Color
    let every: Int
    let moves: Bool
    let shapes: (_ size: CGSize, _ seconds: Double) -> [Float]
    @State private var start = Date.now

    var body: some View {
        TimelineView(.animation(minimumInterval: Double(max(every, 8)) / 1000, paused: !moves)) { now in
            Canvas { drawing, size in Self.draw(shapes(size, moves ? now.date.timeIntervalSince(start) : 0), in: drawing, ground) }
        }
        .accessibilityHidden(true)
    }

    static func draw(_ f: [Float], in drawing: GraphicsContext, _ ground: Color) {
        var at = 0
        while at < f.count {
            let kind = Int(f[at])
            let end = at + (kind == 3 && at + 6 < f.count ? 7 + Int(f[at + 6]) : [0: 12, 1: 10, 2: 8, 4: 8, 5: 14][kind] ?? f.count)
            guard end <= f.count, end > at else { return }
            draw(kind, f[at..<end].map { CGFloat($0) }, in: drawing, ground)
            at = end
        }
    }

    /// `v` holds a shape as the core sends it, its kind first.
    private static func draw(_ kind: Int, _ v: [CGFloat], in drawing: GraphicsContext, _ ground: Color) {
        let box = { CGRect(x: v[1], y: v[2], width: max(0, v[3]), height: max(0, v[4])) }
        let circle = { Path(ellipseIn: CGRect(x: v[1] - v[3], y: v[2] - v[3], width: 2 * v[3], height: 2 * v[3])) }
        switch kind {
        case 0: drawing.fill(Path(roundedRect: box(), cornerRadius: v[5], style: .circular), with: paint(v[6...], box(), hypot(v[3], v[4]) / 2))
        case 1: drawing.fill(circle(), with: paint(v[4...], circle().boundingRect, v[3]))
        case 2: drawing.stroke(Path { $0.addLines([CGPoint(x: v[1], y: v[2]), CGPoint(x: v[3], y: v[4])]) }, with: .color(color(v[6], v[7])), lineWidth: v[5])
        case 3: drawing.withCGContext { write(v, in: $0) }
        case 4:
            var drawing = drawing
            if v[7] > 0 { drawing.addFilter(.blur(radius: v[7] / 2)) }
            drawing.opacity *= v[6]
            drawing.fill(Path(roundedRect: box(), cornerRadius: v[5], style: .circular), with: .color(ground))
        case 5:
            let stops = stride(from: 6, to: 14, by: 2).map { Gradient.Stop(color: color(v[4], v[5]).opacity(v[$0 + 1]), location: v[$0]) }
            drawing.fill(circle(), with: .radialGradient(Gradient(stops: stops), center: CGPoint(x: v[1], y: v[2]), startRadius: 0, endRadius: max(v[3], 0.01)))
        default: break
        }
    }

    private static func color(_ rg: CGFloat, _ ba: CGFloat) -> Color {
        let (rg, ba) = (Int(rg), Int(ba))
        return Color(.sRGB, red: Double(rg >> 8) / 255, green: Double(rg & 255) / 255, blue: Double(ba >> 8) / 255, opacity: Double(ba & 255) / 255)
    }

    /// One colour, or two along a line at an angle as in CSS or out from the middle.
    private static func paint(_ p: ArraySlice<CGFloat>, _ box: CGRect, _ radius: CGFloat) -> GraphicsContext.Shading {
        let p = Array(p)
        let (from, to, middle) = (color(p[1], p[2]), color(p[3], p[4]), CGPoint(x: box.midX, y: box.midY))
        switch p[0] {
        case 1: return slope([from, to], p[5], box)
        case 2: return .radialGradient(Gradient(colors: [from, to]), center: middle, startRadius: 0, endRadius: max(radius, 0.01))
        default: return .color(from)
        }
    }

    /// Colours along a line at an angle as in CSS.
    static func slope(_ colors: [Color], _ angle: CGFloat, _ box: CGRect) -> GraphicsContext.Shading {
        let turn = angle * .pi / 180
        let half = (abs(box.width * sin(turn)) + abs(box.height * cos(turn))) / 2
        let end = CGVector(dx: sin(turn) * half, dy: -cos(turn) * half)
        return .linearGradient(Gradient(colors: colors), startPoint: CGPoint(x: box.midX - end.dx, y: box.midY - end.dy), endPoint: CGPoint(x: box.midX + end.dx, y: box.midY + end.dy))
    }

    private static func write(_ v: [CGFloat], in context: CGContext) {
        let font = CTFontCreateWithName("Menlo" as CFString, v[3], nil)
        let text = String(String.UnicodeScalarView(v[7...].compactMap { Unicode.Scalar(UInt32($0)) }))
        let line = CTLineCreateWithAttributedString(NSAttributedString(string: text, attributes: [.font: font, .foregroundColor: UIColor(color(v[4], v[5]))]))
        context.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        context.textPosition = CGPoint(x: v[1], y: v[2] + CTFontGetAscent(font))
        CTLineDraw(line, context)
    }
}

/// The theme's gradient and the accent over it, which lie beneath the backdrop.
struct Ground: View {
    let look: Look

    var body: some View {
        Canvas { drawing, size in
            let box = CGRect(origin: .zero, size: size)
            drawing.fill(Path(box), with: Painter.slope(look.window, look.slope, box))
            if !look.wash.isEmpty { drawing.fill(Path(box), with: Painter.slope(look.wash, look.washSlope, box)) }
        }
        .accessibilityHidden(true)
    }
}

/// The start page's own ground: the lake, or the backdrop the theme or the user chose.
struct Backdrop: View {
    let state: PhoneState
    /// Whether it may move and follow a finger.
    let live: Bool
    @State private var finger = Finger()

    var body: some View {
        let backdrop = state.backdrop
        let moves = live && backdrop.moves && !state.look.still
        Painter(ground: backdrop.ground, every: backdrop.every, moves: moves || live && backdrop.touches) { size, seconds in
            Core.shared.frame(size, seconds, live && backdrop.touches ? finger.now : [], still: !moves)
        }
        .opacity(backdrop.strength)
        .background { if live, backdrop.touches { Watch(finger: finger) } }
    }
}

/// Where a finger lies on the backdrop, and its last tap, which goes on after it.
private final class Finger {
    var at: CGPoint?
    var tap: (at: CGPoint, when: Date)?

    var now: [Float] {
        let (at, nan) = (at, Float.nan)
        guard let tap else { return at.map { [Float($0.x), Float($0.y)] } ?? [] }
        return [at.map { Float($0.x) } ?? nan, at.map { Float($0.y) } ?? nan, Float(tap.at.x), Float(tap.at.y), Float(-tap.when.timeIntervalSinceNow)]
    }
}

/// Sees every touch of the window and takes none from what lies over the backdrop.
private struct Watch: UIViewRepresentable {
    let finger: Finger

    final class Room: UIView {
        lazy var eye = Eye(target: nil, action: nil)

        override func willMove(toWindow next: UIWindow?) {
            super.willMove(toWindow: next)
            window?.removeGestureRecognizer(eye)
            next?.addGestureRecognizer(eye)
        }
    }

    final class Eye: UIGestureRecognizer {
        var finger: Finger?
        weak var room: UIView?
        private var down = (at: CGPoint.zero, when: 0.0)

        private func follow(_ touches: Set<UITouch>) { finger?.at = touches.first?.location(in: room) }

        override func touchesBegan(_ touches: Set<UITouch>, with _: UIEvent) {
            follow(touches)
            down = (finger?.at ?? .zero, touches.first?.timestamp ?? 0)
        }

        override func touchesMoved(_ touches: Set<UITouch>, with _: UIEvent) { follow(touches) }

        override func touchesEnded(_ touches: Set<UITouch>, with _: UIEvent) {
            if let touch = touches.first, let end = finger?.at, touch.timestamp - down.when < 0.5, hypot(end.x - down.at.x, end.y - down.at.y) < 12 { finger?.tap = (end, .now) }
            finger?.at = nil
            state = .failed
        }

        override func touchesCancelled(_: Set<UITouch>, with _: UIEvent) {
            finger?.at = nil
            state = .failed
        }

        override func canPrevent(_: UIGestureRecognizer) -> Bool { false }
        override func canBePrevented(by _: UIGestureRecognizer) -> Bool { false }
    }

    func makeUIView(context _: Context) -> Room {
        let room = Room()
        room.isUserInteractionEnabled = false
        (room.eye.finger, room.eye.room) = (finger, room)
        (room.eye.cancelsTouchesInView, room.eye.delaysTouchesEnded) = (false, false)
        return room
    }

    func updateUIView(_: Room, context _: Context) {}
}

/// The theme's effect in the search field, as wide and round as the field.
struct SearchEffect: View {
    let look: Look
    let corner: CGFloat

    var body: some View {
        if let effect = look.searchEffect {
            Painter(ground: effect.ground, every: effect.every, moves: !look.still) { size, seconds in
                let moment: Any = look.still ? NSNull() : seconds
                let shapes = Core.shared.ask(command("searchEffect", ["width": size.width, "height": size.height, "corner": min(corner, size.height / 2), "seconds": moment]))
                return (shapes as? [NSNumber])?.map(\.floatValue) ?? []
            }
        }
    }
}
