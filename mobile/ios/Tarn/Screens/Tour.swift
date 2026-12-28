// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// A scene's own colours, which the look chosen in it decides.
struct Scenery {
    let text, muted, glass, line, dots, low, vignette, side: Color
    let stage, glow, window, button: [Color]
    let lights: [Double]
    let stars: Bool

    init(_ of: JSON) {
        let pair = { (name: String) in (of[name] as? [String] ?? ["#000", "#000"]).map(Color.init(hex:)) }
        (text, muted, glass, line, dots) = (of.color("text"), of.color("muted"), of.color("glass"), of.color("line"), of.color("dots"))
        (low, vignette, side, stars) = (of.color("lowGlow"), of.color("vignette"), of.color("side"), of.on("stars"))
        (stage, glow, window, button) = (pair("stage"), pair("glow"), pair("window"), pair("button"))
        lights = of["lights"] as? [Double] ?? [0, 0, 0]
    }
}

/// A radial light that reaches the corners of its box at 1, solid up to `from` and gone at `to`.
private func light(_ color: Color, _ from: CGFloat, _ to: CGFloat) -> EllipticalGradient {
    EllipticalGradient(colors: [color, color.opacity(0)], center: .center, startRadiusFraction: from / 2.squareRoot(), endRadiusFraction: to / 2.squareRoot())
}

/// The same scatter at every start, for the stars and the streaks.
private func scatter(_ x: Int32, _ y: Int32) -> Double {
    var h = UInt32(bitPattern: x &* 374_761_393) &+ UInt32(bitPattern: y &* 668_265_263)
    h = (h ^ (h >> 13)) &* 1_274_126_177
    return Double(h ^ (h >> 16)) / Double(UInt32.max)
}

/// The look's gradient, three soft lights that drift, stars where the look has them and a vignette.
private struct Atmosphere: View {
    let stage: Scenery
    let still: Bool

    var body: some View {
        GeometryReader { room in
            let size = room.size
            ZStack(alignment: .topLeading) {
                LinearGradient(colors: stage.stage, startPoint: .top, endPoint: .bottom)
                Drifting(color: stage.glow[0], strength: stage.lights[0], place: CGRect(x: -0.107, y: -0.229, width: 0.554, height: 0.6), by: CGSize(width: 120, height: 60), scale: 1.1, seconds: 22, still: still, size: size)
                Drifting(color: stage.glow[1], strength: stage.lights[1], place: CGRect(x: 0.705, y: 0.171, width: 0.464, height: 0.543), by: CGSize(width: -100, height: -40), scale: 0.92, seconds: 26, still: still, size: size)
                Drifting(color: stage.low, strength: stage.lights[2], place: CGRect(x: 0.179, y: 0.743, width: 0.625, height: 0.429), by: CGSize(width: 120, height: 60), scale: 1.1, seconds: 30, back: true, still: still, size: size)
                Canvas { drawing, size in
                    for i in Int32(0)..<140 {
                        let r = scatter(i, 3) < 0.9 ? 0.5 + scatter(i, 4) * 0.6 : 1.2
                        let at = CGPoint(x: scatter(i, 1) * size.width, y: scatter(i, 2) * size.height * 0.8)
                        drawing.fill(Path(ellipseIn: CGRect(x: at.x - r, y: at.y - r, width: 2 * r, height: 2 * r)), with: .color(Color(hex: "#dcecff").opacity(0.15 + scatter(i, 5) * 0.6)))
                    }
                }
                .opacity(stage.stars ? 0.7 : 0)
                EllipticalGradient(colors: [stage.vignette.opacity(0), stage.vignette], center: .center, startRadiusFraction: 0.55 / 2.squareRoot(), endRadiusFraction: 1 / 2.squareRoot())
            }
            .frame(width: size.width, height: size.height).clipped()
        }
        .ignoresSafeArea()
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }

    private struct Drifting: View {
        let color: Color
        let strength: Double
        let place: CGRect
        let by: CGSize
        let scale, seconds: CGFloat
        var back = false
        let still: Bool
        let size: CGSize
        @State private var away = false

        var body: some View {
            // Its soft edge reaches a fifth past its shape on each side.
            let box = place.insetBy(dx: -place.width * 0.2, dy: -place.height * 0.2)
            let out = !still && away != back
            light(color, 0.36, 0.68)
                .opacity(strength)
                .frame(width: box.width * size.width, height: box.height * size.height)
                .scaleEffect(out ? scale : 1)
                .offset(x: box.minX * size.width + (out ? by.width : 0), y: box.minY * size.height + (out ? by.height : 0))
                .onAppear { if !still { withAnimation(.easeInOut(duration: seconds).repeatForever()) { away = true } } }
        }
    }
}

/// Comes up in its turn when the scene opens; in place at once with reduced motion.
struct Risen: ViewModifier {
    let turn: Int
    let still: Bool
    var after: [Double] = [0, 0.12, 0.24, 0.38, 0.55, 0.75]
    var from: CGFloat = 14
    @State private var up = false

    func body(content: Content) -> some View {
        content.opacity(up || still ? 1 : 0).offset(y: up || still ? 0 : from)
            .onAppear { withAnimation(.easeOut(duration: 1).delay(after[turn])) { up = true } }
    }
}

/// Text in a size of the design, which grows with the user's text size.
private struct Sized: ViewModifier {
    @ScaledMetric var size: CGFloat
    let weight: Font.Weight

    init(_ size: CGFloat, _ weight: Font.Weight, _ style: Font.TextStyle) {
        _size = ScaledMetric(wrappedValue: size, relativeTo: style)
        self.weight = weight
    }

    func body(content: Content) -> some View { content.font(.system(size: size, weight: weight)) }
}

private extension View {
    func sized(_ size: CGFloat, _ weight: Font.Weight = .regular, _ style: Font.TextStyle = .subheadline) -> some View { modifier(Sized(size, weight, style)) }
    func glass(_ stage: Scenery, _ radius: CGFloat) -> some View {
        background {
            RoundedRectangle(cornerRadius: radius).fill(.black.opacity(0.6)).padding(24).blur(radius: 20).offset(y: 20)
            RoundedRectangle(cornerRadius: radius).fill(.ultraThinMaterial.opacity(0.35))
            RoundedRectangle(cornerRadius: radius).fill(stage.glass)
        }
        .overlay(RoundedRectangle(cornerRadius: radius).strokeBorder(stage.line))
    }
}

/// The five scenes of the first start, as `browser_core::onboarding::tour` words and orders them.
struct Tour: View {
    let setup, scene: JSON
    let look: Look
    private static let band: CGFloat = 56

    var body: some View {
        let (stage, id) = (Scenery(scene.part("colors")), scene.text("id"))
        ZStack {
            Atmosphere(stage: stage, still: look.still)
            if id == "hello" { Hello(scene: scene, stage: stage, still: look.still) } else {
                GeometryReader { room in
                    let narrow = room.size.width < 700
                    ScrollView {
                        VStack(spacing: 0) { content(id, stage, narrow, room.size.width) }
                            .padding(.horizontal, narrow ? 16 : 32).padding(.top, 72).padding(.bottom, narrow ? 20 : 72 - Self.band)
                            .frame(maxWidth: .infinity, minHeight: room.size.height - Self.band)
                    }
                    .scrollBounceBehavior(.basedOnSize).scrollClipDisabled(false)
                    .padding(.bottom, Self.band)
                }
                .id(id)
                chrome(stage).transition(.opacity)
            }
        }
    }

    @ViewBuilder private func content(_ id: String, _ stage: Scenery, _ narrow: Bool, _ width: CGFloat) -> some View {
        switch id {
        case "bring":
            heading(stage, narrow)
            said(stage, narrow)
            Sources(sources: scene.list("sources"), stage: stage, narrow: narrow).padding(.top, 36).modifier(Risen(turn: 3, still: look.still))
            next(stage, 4)
            second(stage, 5)
            wrong
        case "look":
            heading(stage, narrow)
            said(stage, narrow)
            HStack(alignment: .top, spacing: narrow ? 10 : 18) {
                let looks = scene.list("looks")
                ForEach(looks.indices, id: \.self) { Preview(ix: $0, look: looks[$0], stage: stage, narrow: narrow) }
            }
            .frame(maxWidth: 900).padding(.top, 34).modifier(Risen(turn: 3, still: look.still))
            if case let tabs = scene.list("tabs"), !tabs.isEmpty { Glassy(options: tabs, stage: stage).modifier(Risen(turn: 4, still: look.still)) }
            next(stage, 5)
            wrong
        case "shield": Guarding(scene: scene, stage: stage, still: look.still, narrow: narrow, width: width, title: heading(stage, narrow, .leading), text: said(stage, narrow, 380, .leading), next: next(stage, 5), wrong: wrong)
        default:
            heading(stage, narrow).frame(maxWidth: 640)
            if let card = scene.shown("card") {
                let scale = narrow ? min(1.1, max(0.5, (width - 64) / 360)) : 1.1
                ShieldCard(faces: card.part("faces"), still: look.still, turns: true).frame(width: 360 * scale, height: 216 * scale)
                    .background(RoundedRectangle(cornerRadius: 18 * scale).fill(Color(hex: "#0a1e5a").opacity(0.9)).padding(30).blur(radius: 40).offset(y: 40))
                    .padding(16).padding(.top, 34).modifier(Risen(turn: 2, still: look.still))
            }
            Text(scene.text("note")).sized(12, .regular, .footnote).foregroundStyle(stage.muted).multilineTextAlignment(.center).padding(.top, 22).modifier(Risen(turn: 3, still: look.still))
            next(stage, 4)
            second(stage, 5)
            wrong
        }
    }

    private func heading(_ stage: Scenery, _ narrow: Bool, _ side: TextAlignment = .center) -> some View {
        Text(scene.text("title")).sized(narrow ? 34 : 54, .bold, .largeTitle).foregroundStyle(stage.text).multilineTextAlignment(narrow ? .center : side)
            .accessibilityAddTraits(.isHeader).modifier(Risen(turn: 1, still: look.still))
    }

    private func said(_ stage: Scenery, _ narrow: Bool, _ most: CGFloat = 520, _ side: TextAlignment = .center) -> some View {
        Text(scene.text("text")).sized(narrow ? 15 : 17).foregroundStyle(stage.muted).multilineTextAlignment(narrow ? .center : side).frame(maxWidth: most, alignment: narrow || side == .center ? .center : .leading)
            .padding(.top, 14).modifier(Risen(turn: 2, still: look.still))
    }

    private func next(_ stage: Scenery, _ turn: Int) -> some View { Onward(act: scene.part("primary"), stage: stage).padding(.top, 34).modifier(Risen(turn: turn, still: look.still)) }

    private func second(_ stage: Scenery, _ turn: Int) -> some View {
        let act = scene.part("secondary")
        return Button { Doing.run(act) } label: { Text(act.text("label")).sized(13).foregroundStyle(stage.muted).padding(.horizontal, 12).frame(minHeight: 44).contentShape(.capsule) }
            .buttonStyle(Sinks()).padding(.top, 14).modifier(Risen(turn: turn, still: look.still))
    }

    @ViewBuilder private var wrong: some View { if let error = setup.words("error") { Wrong(text: error, look: look) } }

    /// The brand, Skip and the progress dots.
    private func chrome(_ stage: Scenery) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 9) {
                TarnMark(size: 22)
                Text(scene.text("brand")).sized(13, .semibold).foregroundStyle(stage.text)
                Spacer()
                let skip = scene.part("skip")
                Button { Doing.run(skip) } label: { Text(skip.text("label")).sized(12, .regular, .footnote).foregroundStyle(stage.muted).padding(.horizontal, 12).frame(minHeight: 44).contentShape(.rect) }.buttonStyle(Sinks())
            }
            .padding(.leading, 28).padding(.trailing, 16).padding(.top, 14)
            Spacer()
            HStack(spacing: 0) {
                let dots = scene.list("dots")
                ForEach(dots.indices, id: \.self) { at in
                    let chosen = dots[at].on("chosen")
                    Button { Doing.run(dots[at]) } label: { Capsule().fill(chosen ? stage.text : stage.dots).frame(width: chosen ? 22 : 6, height: 6).frame(minWidth: 28).frame(height: 44).contentShape(.rect) }
                        .buttonStyle(Sinks()).accessibilityLabel(dots[at].text("label")).accessibilityAddTraits(chosen ? .isSelected : [])
                }
            }
            .animation(look.still ? nil : .easeInOut(duration: 0.5), value: scene.text("id"))
            .padding(.bottom, Self.band - 44)
        }
    }
}

/// Tarn's mark.
struct TarnMark: View {
    let size: CGFloat
    static let picture = UIImage(named: "icon.png")

    var body: some View {
        if let picture = Self.picture { Image(uiImage: picture).resizable().frame(width: size, height: size).clipShape(.rect(cornerRadius: size * 0.225, style: .continuous)).accessibilityHidden(true) }
    }
}

/// The scene's main button, glowing in the look's colours.
private struct Onward: View {
    let act: JSON
    let stage: Scenery

    var body: some View {
        Button { Doing.run(act) } label: {
            Text(act.text("label")).sized(15, .semibold).foregroundStyle(stage.button[1]).multilineTextAlignment(.center)
                .padding(.horizontal, 24).frame(minHeight: 50)
                .background {
                    Capsule().fill(Color(hex: "#5aa8f0").opacity(0.6)).padding(10).blur(radius: 15).offset(y: 10)
                    Capsule().fill(stage.button[0].shadow(.inner(color: .black.opacity(0.12), radius: 0, y: -1)))
                }
                .contentShape(.capsule)
        }
        .buttonStyle(Sinks())
    }
}

/// Where the glide left the mark and the name, with the way on beneath. Without the glide it assembles itself.
private struct Hello: View {
    let scene: JSON
    let stage: Scenery
    let still: Bool

    var body: some View {
        GeometryReader { room in
            let at = Core.shared.ask(command("setup", ["act": "introAt", "width": room.size.width, "height": room.size.height])) as? JSON ?? [:]
            let (icon, name, line) = (at.part("icon"), at.part("name"), at.part("tagline"))
            let there = still || scene.on("glided")
            ZStack(alignment: .top) {
                TarnMark(size: numbers(icon, "size")).position(x: numbers(icon, "x") + numbers(icon, "size") / 2, y: numbers(icon, "y") + numbers(icon, "size") / 2)
                    .modifier(Risen(turn: 0, still: there, after: [0], from: 0))
                ZStack(alignment: .top) {
                    HStack(spacing: 0) {
                        let letters = Array(scene.text("title"))
                        ForEach(letters.indices, id: \.self) { ix in
                            Text(String(letters[ix])).font(.system(size: max(1, numbers(name, "size")), weight: .bold)).foregroundStyle(stage.text)
                                .modifier(Risen(turn: 0, still: there, after: [Double(ix) * 0.08], from: 22))
                        }
                    }
                    .frame(maxWidth: .infinity).offset(y: numbers(name, "top"))
                    Glided(text: scene.text("text"), at: line, color: stage.muted).modifier(Risen(turn: 0, still: there, after: [0.6], from: 10))
                }
                .accessibilityElement(children: .ignore).accessibilityLabel(scene.text("title") + ". " + scene.text("text"))
                Onward(act: scene.part("primary"), stage: stage).fixedSize().modifier(Risen(turn: 0, still: there, after: [1], from: 10))
                    .frame(maxWidth: .infinity).offset(y: numbers(at, "button"))
            }
        }
        .ignoresSafeArea()
    }
}

private struct Sources: View {
    let sources: [JSON]
    let stage: Scenery
    let narrow: Bool

    var body: some View {
        Flow(gap: 14, middle: true) {
            ForEach(sources.indices, id: \.self) { at in
                let (source, chosen) = (sources[at], sources[at].on("chosen"))
                Button { Doing.run(source) } label: {
                    VStack(spacing: 10) {
                        Logo(logo: source.part("logo"), size: narrow ? 44 : 56)
                        Text(source.text("label")).sized(12.5, .regular, .footnote).foregroundStyle(chosen ? stage.text : stage.muted).multilineTextAlignment(.center)
                    }
                    .frame(width: narrow ? 96 : 112).frame(minHeight: narrow ? 104 : 120)
                    .background(chosen ? Color(hex: "#78b4ff1f") : stage.glass, in: .rect(cornerRadius: 20))
                    .overlay(RoundedRectangle(cornerRadius: 20).strokeBorder(chosen ? Color(hex: "#a0cdff99") : stage.line))
                    .background(RoundedRectangle(cornerRadius: 24).strokeBorder(Color(hex: "#5aa8f026"), lineWidth: 4).padding(-4).opacity(chosen ? 1 : 0))
                }
                .buttonStyle(Sinks()).accessibilityAddTraits(chosen ? .isSelected : [])
            }
        }
    }
}

/// A look as a small window over its own lake, with its sidebar and address bar.
private struct Preview: View {
    let ix: Int
    let look: JSON
    let stage: Scenery
    let narrow: Bool
    @State private var lines: [JSON] = []
    private static let columns = 70

    var body: some View {
        let (own, chosen, drawn) = (Scenery(look.part("colors")), look.on("chosen"), lines)
        Button { Doing.run(look) } label: {
            VStack(spacing: 12) {
                Canvas { drawing, size in
                    for line in drawn {
                        var drawing = drawing
                        let high = numbers(line, "size")
                        drawing.translateBy(x: numbers(line, "x"), y: numbers(line, "y"))
                        let letter = ("M" as NSString).size(withAttributes: [.font: UIFont(name: "Menlo", size: high) ?? .monospacedSystemFont(ofSize: high, weight: .regular)]).width
                        drawing.scaleBy(x: size.width / CGFloat(Self.columns) / letter, y: 1)
                        drawing.draw(Text(line.text("text")).font(.custom("Menlo", fixedSize: high)).foregroundStyle(line.color("color")), at: .zero, anchor: .topLeading)
                    }
                    let (edge, field) = (size.width * 0.22, CGRect(x: size.width * 0.34, y: size.height * 0.38, width: size.width * 0.54, height: 18))
                    drawing.fill(Path(CGRect(x: 0, y: 0, width: edge, height: size.height)), with: .color(own.side))
                    drawing.fill(Path(CGRect(x: edge - 1, y: 0, width: 1, height: size.height)), with: .color(.white.opacity(0.06)))
                    for dot in 0..<3 { drawing.fill(Path(ellipseIn: CGRect(x: 8 + CGFloat(dot) * 8, y: 8, width: 5, height: 5)), with: .color(.white.opacity(0.35))) }
                    drawing.fill(Path(roundedRect: field, cornerRadius: 6), with: .color(own.side))
                    drawing.stroke(Path(roundedRect: field.insetBy(dx: 0.5, dy: 0.5), cornerRadius: 5.5), with: .color(Color(hex: "#7f7f7f40")))
                }
                .background(LinearGradient(colors: own.window, startPoint: .top, endPoint: .bottom))
                .frame(height: narrow ? 96 : 176)
                .clipShape(.rect(cornerRadius: 16))
                .overlay(RoundedRectangle(cornerRadius: 16).strokeBorder(stage.line))
                .background {
                    if chosen {
                        RoundedRectangle(cornerRadius: 22).fill(Color(hex: "#5aa8f040")).padding(-6)
                        RoundedRectangle(cornerRadius: 18).fill(.white.opacity(0.85)).padding(-2)
                    } else {
                        RoundedRectangle(cornerRadius: 16).fill(.black.opacity(0.7)).padding(26).blur(radius: 25).offset(y: 24)
                    }
                }
                .fontDesign(nil)
                .onGeometryChange(for: CGSize.self) { $0.size } action: { size in
                    lines = Core.shared.ask(command("setup", ["act": "preview", "ix": ix, "width": size.width, "height": size.height, "columns": Self.columns])) as? [JSON] ?? []
                }
                Text(look.text("label")).sized(13, .medium).foregroundStyle(chosen ? stage.text : stage.muted).multilineTextAlignment(.center)
            }
            .frame(maxWidth: narrow ? .infinity : 280)
        }
        .buttonStyle(Sinks()).accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

/// Glass segments, the chosen one lit.
private struct Glassy: View {
    let options: [JSON]
    let stage: Scenery
    var chosen: () -> Void = {}

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 2) { all }
            VStack(spacing: 2) { all }
        }
        .padding(3).glass(stage, 12).padding(.top, 22)
    }

    private var all: some View {
        ForEach(options.indices, id: \.self) { at in
            let on = options[at].on("chosen")
            Button {
                Doing.run(options[at])
                chosen()
            } label: {
                Text(options[at].text("label")).sized(12.5, .medium, .footnote).fixedSize().foregroundStyle(on ? stage.text : stage.muted)
                    .padding(.horizontal, 16).frame(minHeight: 40).background(.white.opacity(on ? 0.14 : 0), in: .rect(cornerRadius: 9)).contentShape(.rect)
            }
            .buttonStyle(Sinks()).accessibilityAddTraits(on ? .isSelected : [])
        }
    }
}

/// How much is stopped at each level, on a page built into Tarn that streaks of trackers fly at.
private struct Guarding<Title: View, Said: View, Next: View, Wrong: View>: View {
    let scene: JSON
    let stage: Scenery
    let still, narrow: Bool
    let width: CGFloat
    let title: Title
    let text: Said
    let next: Next
    let wrong: Wrong
    @State private var started = false

    var body: some View {
        let sample = scene.part("sample")
        let count = started || still ? sample.number("stopped") : 0
        let words = VStack(alignment: narrow ? .center : .leading, spacing: 0) {
            title
            text
            HStack(alignment: .bottom, spacing: 12) {
                Counted(value: Double(count)).foregroundStyle(stage.text)
                Text(sample.text("label")).sized(14).foregroundStyle(stage.muted).fixedSize(horizontal: false, vertical: true).frame(maxWidth: 160, alignment: .leading).padding(.bottom, 8)
            }
            .animation(still ? nil : .easeOut(duration: 1.1), value: count)
            .padding(.top, 28).accessibilityElement(children: .ignore).accessibilityLabel(sample.text("spoken"))
            .modifier(Risen(turn: 3, still: still))
            Glassy(options: scene.list("levels"), stage: stage) { AccessibilityNotification.Announcement(scene.text("note")).post() }.modifier(Risen(turn: 4, still: still))
            Text(scene.text("note")).sized(12.5, .regular, .footnote).foregroundStyle(stage.muted).multilineTextAlignment(narrow ? .center : .leading).padding(.top, 10).frame(minHeight: 28, alignment: .bottom).modifier(Risen(turn: 4, still: still))
            next
            wrong
        }
        Group {
            if narrow {
                VStack(spacing: 24) {
                    words
                    attack(sample, 48, min(0.8, max(0.4, (width - 72) / Sample.size.width))).frame(height: 300).padding(.horizontal, -16)
                }
            } else {
                let k = min(1.25, max(0.5, width / 1120))
                HStack(spacing: 40 * k) {
                    words.frame(maxWidth: 420, alignment: .leading)
                    attack(sample, 70, k).frame(width: (Sample.size.width + 90) * k, height: (Sample.size.height + 20) * k)
                }
            }
        }
        .task {
            if !still { try? await Task.sleep(for: .seconds(0.9)) }
            started = true
        }
    }

    private func attack(_ sample: JSON, _ left: CGFloat, _ scale: CGFloat) -> some View {
        let page = Sample.size
        return ZStack(alignment: .topLeading) {
            if !still { Streaks(edge: left - 12 * scale, top: 10 + 20 * scale, bottom: 10 + (page.height - 20) * scale, burst: started ? sample.number("streaks") : 0) }
            light(Color(hex: "#8cc8ff").opacity(0.8), 0, 1 / 2.squareRoot()).frame(width: 18, height: (page.height + 20) * scale).offset(x: left - 14 * scale - 4, y: 10 - 10 * scale)
            Sample(sample: sample, still: still)
                .scaleEffect(scale, anchor: .topLeading).frame(width: page.width * scale, height: page.height * scale, alignment: .topLeading).offset(x: left, y: 10)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .allowsHitTesting(false).accessibilityHidden(true)
    }
}

/// A number that counts to its value.
private struct Counted: View, Animatable {
    var value: Double

    var animatableData: Double {
        get { value }
        set { value = newValue }
    }

    var body: some View { Text(verbatim: String(Int(value.rounded()))).font(.system(size: 64, weight: .semibold)).monospacedDigit() }
}

/// A page whose advertisements go as they would on the web, tilted. It is always printed dark on white.
private struct Sample: View {
    let sample: JSON
    let still: Bool
    @State private var gone: Set<Int> = []
    @State private var there = false
    static let size = CGSize(width: 420, height: 400)

    var body: some View {
        let blocks = sample.list("blocks")
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                ForEach(0..<3, id: \.self) { _ in Circle().fill(Color(hex: "#e3e1dd")).frame(width: 7, height: 7) }
                Text(sample.text("host")).font(.system(size: 11)).foregroundStyle(Color(hex: "#8a93a0")).padding(.horizontal, 10).padding(.vertical, 3).background(Color(hex: "#f1efeb"), in: .rect(cornerRadius: 6)).padding(.leading, 4)
            }
            .padding(.horizontal, 12).frame(maxWidth: .infinity, alignment: .leading).frame(height: 34)
            .overlay(alignment: .bottom) { Color(hex: "#eeeeee").frame(height: 1) }
            VStack(alignment: .leading, spacing: 0) { ForEach(blocks.indices, id: \.self) { block(blocks[$0], $0) } }.padding(.horizontal, 24).padding(.vertical, 20)
        }
        .frame(width: Self.size.width, height: Self.size.height, alignment: .topLeading)
        .fontDesign(nil)
        .background(Color(hex: "#fbfaf8")).clipShape(.rect(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 15).strokeBorder(.white.opacity(0.08)).padding(-1))
        .rotation3DEffect(.degrees(2), axis: (1, 0, 0), perspective: 0.6)
        .rotation3DEffect(.degrees(there || still ? -9 : -14), axis: (0, 1, 0), perspective: 0.6)
        .background(RoundedRectangle(cornerRadius: 14).fill(.black.opacity(0.8)).padding(50).blur(radius: 50).offset(y: 50))
        .opacity(there || still ? 1 : 0)
        .onAppear {
            withAnimation(.easeOut(duration: 1.4).delay(0.3)) { there = true }
            for (turn, at) in blocks.indices.filter({ blocks[$0].text("kind") == "blocked" }).enumerated() {
                withAnimation(still ? nil : .easeInOut(duration: 0.7).delay(1.4 + 0.35 * Double(turn))) { _ = gone.insert(at) }
            }
        }
    }

    @ViewBuilder private func block(_ block: JSON, _ at: Int) -> some View {
        switch block.text("kind") {
        case "picture":
            let stops = sample.list("picture").map { Gradient.Stop(color: $0.color("color"), location: numbers($0, "at")) }
            LinearGradient(stops: stops, startPoint: .top, endPoint: .bottom).frame(height: numbers(block, "height")).clipShape(.rect(cornerRadius: 8)).padding(.bottom, 14)
        case "title": Text(block.text("text")).font(.custom("Georgia-Bold", fixedSize: 22)).foregroundStyle(Color(hex: "#1d2430")).fixedSize(horizontal: false, vertical: true).padding(.bottom, 10)
        case "text": Text(block.text("text")).font(.custom("Georgia", fixedSize: 12.5)).foregroundStyle(Color(hex: "#4a5260")).fixedSize(horizontal: false, vertical: true).padding(.bottom, 9)
        default:
            let left: CGFloat = gone.contains(at) ? 0 : 1
            Text(block.text("text")).font(.system(size: 10, weight: .semibold)).foregroundStyle(.black.opacity(0.35))
                .frame(maxWidth: .infinity).frame(height: numbers(block, "height") * left).background(Color(hex: "#e9e6e1"), in: .rect(cornerRadius: 8)).clipped()
                .padding(.vertical, 12 * left).opacity(left)
        }
    }
}

/// Trackers that fly at the page and break on its edge.
private struct Streaks: View {
    let edge, top, bottom: CGFloat
    let burst: Int
    @State private var flight = Flight()

    var body: some View {
        TimelineView(.animation) { now in
            Canvas { drawing, _ in
                flight.go(to: now.date, edge, top, bottom)
                for streak in flight.live {
                    if !streak.hit || streak.life > 0.7 {
                        var line = Path()
                        line.move(to: CGPoint(x: max(0, streak.x - streak.length), y: streak.y))
                        line.addLine(to: CGPoint(x: min(streak.x, edge - 4), y: streak.y))
                        let ink = Gradient(colors: [Color(hex: "#ff787800"), Color(hex: "#ffaaa0d9")])
                        drawing.stroke(line, with: .linearGradient(ink, startPoint: CGPoint(x: streak.x - streak.length, y: streak.y), endPoint: CGPoint(x: streak.x, y: streak.y)), lineWidth: 1.4)
                    }
                    for spark in streak.sparks where spark.life > 0 {
                        drawing.fill(Path(CGRect(x: spark.x, y: spark.y, width: 1.6, height: 1.6)), with: .color(Color(hex: "#aad7ff").opacity(spark.life)))
                    }
                }
            }
        }
        .onChange(of: burst, initial: true) { for _ in 0..<burst { flight.spawn(top, bottom) } }
    }

    private final class Flight {
        struct Spark { var x, y, dx, dy, life: Double }
        struct Streak { var y, x, speed, length: Double, life = 1.0, hit = false, sparks: [Spark] = [] }
        var live: [Streak] = []
        private var (seed, last) = (Int32(0), Date.now)

        private func random() -> Double {
            seed += 1
            return scatter(seed, 77)
        }

        func spawn(_ top: Double, _ bottom: Double) {
            live.append(Streak(y: top + random() * (bottom - top), x: -60 - random() * 200, speed: 7 + random() * 7, length: 60 + random() * 90))
        }

        func go(to now: Date, _ edge: Double, _ top: Double, _ bottom: Double) {
            let steps = min(8, Int(now.timeIntervalSince(last) / 0.016))
            if steps > 0 { last = now }
            for _ in 0..<max(0, steps) { step(edge, top, bottom) }
        }

        private func step(_ edge: Double, _ top: Double, _ bottom: Double) {
            if random() < 0.08 { spawn(top, bottom) }
            for at in live.indices {
                if live[at].hit { live[at].life -= 0.04 } else {
                    live[at].x += live[at].speed
                    if live[at].x >= edge - 4 {
                        live[at].hit = true
                        live[at].sparks = (0..<7).map { _ in Spark(x: edge - 4, y: live[at].y, dx: -random() * 2.5, dy: (random() - 0.5) * 3, life: 1) }
                    }
                }
                for spark in live[at].sparks.indices {
                    live[at].sparks[spark].x += live[at].sparks[spark].dx
                    live[at].sparks[spark].y += live[at].sparks[spark].dy
                    live[at].sparks[spark].life -= 0.035
                }
            }
            live.removeAll { $0.life <= 0 }
        }
    }
}
