// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// The part of SVG that the core's lake, its Shield card and the icons of `crates/ui/icons` use.
nonisolated final class Svg: NSObject, XMLParserDelegate {
    let name: String
    let values: [String: String]
    private(set) var children: [Svg] = []
    private var words = ""
    private var open: [Svg] = []

    private init(_ name: String, _ values: [String: String]) {
        (self.name, self.values) = (name, values)
    }

    convenience init(_ data: Data) {
        self.init("", [:])
        let parser = XMLParser(data: data)
        parser.delegate = self
        parser.parse()
    }

    func parser(_: XMLParser, didStartElement name: String, namespaceURI _: String?, qualifiedName _: String?, attributes: [String: String]) {
        let next = Svg(name, attributes)
        (open.last ?? self).children.append(next)
        open.append(next)
    }

    func parser(_: XMLParser, foundCharacters text: String) { (open.last ?? self).words += text }

    func parser(_: XMLParser, didEndElement _: String, namespaceURI _: String?, qualifiedName _: String?) {
        open.removeLast()
    }

    private func number(_ key: String, _ otherwise: CGFloat = 0) -> CGFloat { values[key].flatMap(Double.init).map { CGFloat($0) } ?? otherwise }

    /// The outline of this element and all in it, without their transforms.
    var outline: Path {
        switch name {
        case "path": return Path(svg: values["d"] ?? "")
        case "rect":
            let box = CGRect(x: number("x"), y: number("y"), width: number("width"), height: number("height"))
            return Path(roundedRect: box, cornerRadius: number("rx"), style: .circular)
        case "circle":
            let r = number("r")
            return Path(ellipseIn: CGRect(x: number("cx") - r, y: number("cy") - r, width: 2 * r, height: 2 * r))
        case "line": return Path(svg: "M\(number("x1")) \(number("y1"))L\(number("x2")) \(number("y2"))")
        case "polyline": return Path(svg: "M" + (values["points"] ?? ""))
        case "polygon": return Path(svg: "M" + (values["points"] ?? "") + "Z")
        default: return children.reduce(into: Path()) { $0.addPath($1.outline) }
        }
    }

    /// What an element takes from those around it.
    private struct Ink {
        var (fill, stroke) = ("#000", "none")
    }

    /// The size the drawing was made for.
    var size: CGSize { children.first.map { CGSize(width: $0.number("width"), height: $0.number("height")) } ?? .zero }

    func draw(in context: CGContext) {
        var named: [String: Svg] = [:]
        func note(_ svg: Svg) {
            if let id = svg.values["id"] { named["url(#\(id))"] = svg }
            svg.children.forEach(note)
        }
        note(self)
        children.first?.children.forEach { $0.draw(in: context, Ink(), named) }
    }

    private func draw(in context: CGContext, _ ink: Ink, _ named: [String: Svg]) {
        guard name != "defs" else { return }
        let ink = Ink(fill: values["fill"] ?? ink.fill, stroke: values["stroke"] ?? ink.stroke)
        context.saveGState()
        defer { context.restoreGState() }
        context.concatenate(Self.transform(values["transform"] ?? ""))
        if let clip = named[values["clip-path"] ?? ""] {
            context.addPath(clip.outline.cgPath)
            context.clip()
        }
        context.setAlpha(number("opacity", 1))
        if name == "g" {
            context.beginTransparencyLayer(auxiliaryInfo: nil)
            children.forEach { $0.draw(in: context, ink, named) }
            return context.endTransparencyLayer()
        }
        if name == "text" { return write(in: context, ink.fill) }
        let path = outline.cgPath
        if ink.fill != "none" { paint(ink.fill, number("fill-opacity", 1), path, in: context, named) }
        if ink.stroke != "none" {
            let dashes = (values["stroke-dasharray"] ?? "").split { " ,".contains($0) }.compactMap { Double($0) }.map { CGFloat($0) }
            let dashed = dashes.isEmpty ? path : path.copy(dashingWithPhase: 0, lengths: dashes)
            paint(ink.stroke, number("stroke-opacity", 1), dashed.copy(strokingWithWidth: number("stroke-width", 1), lineCap: .butt, lineJoin: .miter, miterLimit: 4), in: context, named, box: path.boundingBox)
        }
    }

    private func paint(_ ink: String, _ opacity: CGFloat, _ path: CGPath, in context: CGContext, _ named: [String: Svg], box: CGRect? = nil) {
        context.saveGState()
        defer { context.restoreGState() }
        context.addPath(path)
        guard let gradient = named[ink] else {
            context.setFillColor(UIColor(Color(hex: ink)).withAlphaComponent(opacity).cgColor)
            return context.fillPath()
        }
        context.clip()
        context.setAlpha(number("opacity", 1) * opacity)
        let colors = gradient.children.map { UIColor(Color(hex: $0.values["stop-color"] ?? "#000")).withAlphaComponent($0.number("stop-opacity", 1)).cgColor }
        guard let shade = CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB), colors: colors as CFArray, locations: gradient.children.map { $0.number("offset") })
        else { return }
        if gradient.values["gradientUnits"] != "userSpaceOnUse", case let box = box ?? path.boundingBox {
            context.concatenate(CGAffineTransform(a: box.width, b: 0, c: 0, d: box.height, tx: box.minX, ty: box.minY))
        }
        context.concatenate(Self.transform(gradient.values["gradientTransform"] ?? ""))
        let point = { (x: String, y: String) in CGPoint(x: gradient.number(x), y: gradient.number(y)) }
        if gradient.name == "radialGradient" {
            context.drawRadialGradient(shade, startCenter: point("cx", "cy"), startRadius: 0, endCenter: point("cx", "cy"), endRadius: gradient.number("r"), options: .drawsAfterEndLocation)
        } else {
            context.drawLinearGradient(shade, start: point("x1", "y1"), end: point("x2", "y2"), options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
        }
    }

    private func write(in context: CGContext, _ ink: String) {
        let weight: UIFont.Weight = [500: .medium, 600: .semibold, 700: .bold, 800: .heavy][Int(number("font-weight", 400))] ?? .regular
        let text = NSAttributedString(string: words, attributes: [
            .font: UIFont.systemFont(ofSize: number("font-size", 16), weight: weight), .foregroundColor: UIColor(Color(hex: ink)).withAlphaComponent(number("fill-opacity", 1)),
        ])
        let line = CTLineCreateWithAttributedString(text)
        let wide = CTLineGetTypographicBounds(line, nil, nil, nil)
        context.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        context.textPosition = CGPoint(x: number("x") - wide * (["middle": 0.5, "end": 1][values["text-anchor"] ?? ""] ?? 0), y: number("y"))
        CTLineDraw(line, context)
    }

    private static func transform(_ text: String) -> CGAffineTransform {
        text.split(separator: ")").reduce(.identity) { whole, step in
            let parts = step.split(separator: "(")
            let by = parts.last?.split { " ,".contains($0) }.compactMap { Double($0) } ?? []
            guard parts.count == 2, let x = by.first, let last = by.last else { return whole }
            if parts[0].hasSuffix("scale") { return whole.scaledBy(x: x, y: last) }
            guard parts[0].hasSuffix("rotate") else { return whole.translatedBy(x: x, y: by.count > 1 ? by[1] : 0) }
            let middle = by.count > 2 ? CGPoint(x: by[1], y: by[2]) : .zero
            return whole.translatedBy(x: middle.x, y: middle.y).rotated(by: x * .pi / 180).translatedBy(x: -middle.x, y: -middle.y)
        }
    }
}

/// A drawing of the core's that covers its place, drawn once for each size and never on the main thread.
struct Drawn: View {
    let svg: String
    @State private var picture: UIImage?
    @Environment(\.displayScale) private var scale

    private struct Wanted: Hashable {
        let svg: String
        let size: CGSize
        let scale: CGFloat
    }

    private static let kept: NSCache<NSNumber, UIImage> = {
        let kept = NSCache<NSNumber, UIImage>()
        kept.countLimit = 60
        return kept
    }()

    var body: some View {
        GeometryReader { room in
            let wanted = Wanted(svg: svg, size: room.size, scale: scale)
            let name = wanted.hashValue as NSNumber
            ZStack { if let shown = Self.kept.object(forKey: name) ?? picture { Image(uiImage: shown).resizable() } }
                .task(id: wanted) {
                    if Self.kept.object(forKey: name) == nil, let drawn = await Self.draw(wanted) { Self.kept.setObject(drawn, forKey: name) }
                    picture = Self.kept.object(forKey: name)
                }
        }
        .accessibilityHidden(true)
    }

    @concurrent private static func draw(_ wanted: Wanted) async -> UIImage? {
        let (svg, size) = (Svg(Data(wanted.svg.utf8)), wanted.size)
        guard size.width > 0, size.height > 0, svg.size.width > 0, svg.size.height > 0 else { return nil }
        let by = max(size.width / svg.size.width, size.height / svg.size.height)
        let format = UIGraphicsImageRendererFormat()
        format.scale = wanted.scale
        return UIGraphicsImageRenderer(size: size, format: format).image {
            $0.cgContext.scaleBy(x: by, y: by)
            svg.draw(in: $0.cgContext)
        }
    }
}

nonisolated extension Path {
    /// The outline of an SVG path's `d`, every command of it.
    init(svg d: String) {
        self.init()
        let text = Array(d.utf8)
        var (at, now, first, bend) = (0, CGPoint.zero, CGPoint.zero, CGPoint.zero)
        var last: UInt8 = 0

        func skip() {
            while at < text.count, [32, 44, 10, 13, 9].contains(text[at]) { at += 1 }
        }
        func digits() {
            while at < text.count, 48...57 ~= text[at] { at += 1 }
        }
        func number() -> CGFloat {
            skip()
            let start = at
            if at < text.count, text[at] == 45 || text[at] == 43 { at += 1 }
            digits()
            if at < text.count, text[at] == 46 { at += 1; digits() }
            if at < text.count, text[at] | 32 == 101 {
                at += 1
                if at < text.count, text[at] == 45 || text[at] == 43 { at += 1 }
                digits()
            }
            if at == start { at = text.count }
            return Double(String(decoding: text[start..<max(start, min(at, text.count))], as: UTF8.self)).map { CGFloat($0) } ?? 0
        }
        /// The flags of an arc may stand without a space between them.
        func flag() -> Bool {
            skip()
            defer { at += 1 }
            return at < text.count && text[at] == 49
        }

        while true {
            skip()
            guard at < text.count else { break }
            var step = last == 77 ? 76 : last == 109 ? 108 : last
            if text[at] | 32 >= 97, text[at] | 32 <= 122 { (step, at) = (text[at], at + 1) }
            let from = step > 96 ? now : .zero
            func point() -> CGPoint {
                let x = number()
                return CGPoint(x: from.x + x, y: from.y + number())
            }
            let mirrored = CGPoint(x: 2 * now.x - bend.x, y: 2 * now.y - bend.y)
            let smooth = { (kinds: [UInt8]) in kinds.contains(last | 32) ? mirrored : now }
            switch step & ~32 {
            case 77:
                now = point()
                first = now
                move(to: now)
            case 76: now = point(); addLine(to: now)
            case 72: now.x = from.x + number(); addLine(to: now)
            case 86: now.y = from.y + number(); addLine(to: now)
            case 67, 83:
                let lead = step & ~32 == 67 ? point() : smooth([99, 115])
                bend = point()
                now = point()
                addCurve(to: now, control1: lead, control2: bend)
            case 81, 84:
                bend = step & ~32 == 81 ? point() : smooth([113, 116])
                now = point()
                addQuadCurve(to: now, control: bend)
            case 65:
                let (rx, ry, turn, large, sweep) = (number(), number(), number(), flag(), flag())
                let to = point()
                arc(from: now, to: to, rx: abs(rx), ry: abs(ry), turn: turn * .pi / 180, large: large, sweep: sweep)
                now = to
            case 90:
                closeSubpath()
                now = first
            default: return
            }
            last = step
        }
    }

    /// SVG 1.1, appendix F.6: from the two ends of an arc to its centre.
    private mutating func arc(from: CGPoint, to: CGPoint, rx: CGFloat, ry: CGFloat, turn: CGFloat, large: Bool, sweep: Bool) {
        guard rx > 0, ry > 0, from != to else { return addLine(to: to) }
        let half = CGPoint(x: (from.x - to.x) / 2, y: (from.y - to.y) / 2).applying(.init(rotationAngle: -turn))
        let grow = max(1, sqrt(pow(half.x / rx, 2) + pow(half.y / ry, 2)))
        let (rx, ry) = (rx * grow, ry * grow)
        let over = pow(rx * half.y, 2) + pow(ry * half.x, 2)
        let far = sqrt(max(0, (pow(rx * ry, 2) - over) / over)) * (large == sweep ? -1 : 1)
        let middle = CGPoint(x: far * rx * half.y / ry, y: -far * ry * half.x / rx)
        let start = atan2((half.y - middle.y) / ry, (half.x - middle.x) / rx)
        var sweeps = atan2((-half.y - middle.y) / ry, (-half.x - middle.x) / rx) - start
        if sweep, sweeps < 0 { sweeps += 2 * .pi }
        if !sweep, sweeps > 0 { sweeps -= 2 * .pi }
        let place = CGAffineTransform(translationX: (from.x + to.x) / 2, y: (from.y + to.y) / 2).rotated(by: turn).translatedBy(x: middle.x, y: middle.y).scaledBy(x: rx, y: ry)
        addRelativeArc(center: .zero, radius: 1, startAngle: .radians(start), delta: .radians(sweeps), transform: place)
    }
}

/// An outline of `crates/ui/icons` or a filled glyph of `crates/ui/brands`, on their 24 by 24 grid.
struct Icon: View {
    let name: String
    let size: CGFloat
    private let folder: String
    private static var known: [String: Path] = [:]

    init(_ name: String, _ size: CGFloat) {
        (self.name, self.size, folder) = (name, size, "icons")
    }

    /// The same for a menu of the system.
    static func image(_ name: String) -> UIImage? {
        let drawing = ImageRenderer(content: Icon(name, 22).foregroundStyle(.black))
        drawing.scale = UITraitCollection.current.displayScale
        return drawing.uiImage?.withRenderingMode(.alwaysTemplate)
    }

    init(brand: String, _ size: CGFloat) {
        (name, self.size, folder) = (brand, size, "brands")
    }

    var body: some View {
        let unit = size / 24
        let path = outline.applying(.init(scaleX: unit, y: unit))
        Group {
            if folder == "brands" { path } else { path.stroke(style: StrokeStyle(lineWidth: 1.9 * unit, lineCap: .round, lineJoin: .round)) }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }

    private var outline: Path {
        let key = folder + name
        if let path = Self.known[key] { return path }
        let file = { Bundle.main.url(forResource: $0, withExtension: "svg", subdirectory: $1).flatMap { try? Data(contentsOf: $0) } }
        let path = (file(name, folder) ?? file("globe", "icons")).map { Svg($0).outline } ?? Path()
        Self.known[key] = path
        return path
    }
}
