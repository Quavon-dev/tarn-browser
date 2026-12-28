// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// The first-run setup as the core leads through it: the glide of the first launch, the tour, then every detail if wanted.
struct Setup: View {
    let setup: JSON
    let look: Look

    var body: some View {
        ZStack {
            if let scene = setup.shown("scene") { Tour(setup: setup, scene: scene, look: look) } else if let step = setup.shown("step") { Steps(setup: setup, step: step, look: look) }
            if let intro = setup.shown("intro") { Intro(intro: intro, still: look.still) }
        }
    }
}

func numbers(_ from: JSON, _ name: String) -> CGFloat { CGFloat(from[name] as? Double ?? 0) }

/// The mark flying over the lake. A tap ends it, and with reduced motion it is over at once.
private struct Intro: View {
    let intro: JSON
    let still: Bool
    @State private var start = Date.now

    var body: some View {
        GeometryReader { room in
            TimelineView(.animation(paused: still)) { now in
                let seconds = now.date.timeIntervalSince(start)
                let at = Core.shared.ask(command("setup", ["act": "introAt", "width": room.size.width, "height": room.size.height, "seconds": seconds])) as? JSON ?? [:]
                ZStack(alignment: .top) {
                    Canvas { drawing, size in Painter.draw(Core.shared.frame(size, seconds, [], still: false), in: drawing, .black) }
                    let (icon, size) = (at.part("icon"), numbers(at.part("icon"), "size"))
                    TarnMark(size: size).opacity(numbers(icon, "opacity")).position(x: numbers(icon, "x") + size / 2, y: numbers(icon, "y") + size / 2)
                    Glided(text: intro.text("name"), at: at.part("name"), color: intro.color("nameColor"), weight: .bold)
                    Glided(text: intro.text("tagline"), at: at.part("tagline"), color: intro.color("taglineColor"))
                    Text(intro.text("hint")).font(.subheadline).foregroundStyle(intro.color("hintColor")).opacity(numbers(at, "hint")).frame(maxHeight: .infinity, alignment: .bottom).padding(.bottom, 48)
                }
                .opacity(still ? 0 : numbers(at, "veil"))
            }
        }
        .ignoresSafeArea()
        .contentShape(.rect)
        .onTapGesture(perform: end)
        .task {
            if !still { try? await Task.sleep(for: .seconds(numbers(intro, "seconds"))) }
            if !Task.isCancelled { end() }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(intro.text("spoken"))
        .accessibilityAddTraits(.isButton)
        .accessibilityHint(intro.text("label"))
        .accessibilityAction(.default, end)
    }

    private func end() { Core.shared.call(intro.part("done")) }
}

/// A centred line at the height and in the size the glide gives it, whatever the user's text size.
struct Glided: View {
    let text: String
    let at: JSON
    let color: Color
    var weight = Font.Weight.regular

    var body: some View {
        Text(text).font(.system(size: max(1, numbers(at, "size")), weight: weight)).foregroundStyle(color).multilineTextAlignment(.center)
            .opacity(numbers(at, "opacity")).frame(maxWidth: .infinity).offset(y: numbers(at, "top"))
    }
}

/// A site's or an app's logo: its icon, its brand's glyph or its letter.
struct Logo: View {
    let logo: JSON
    let size: CGFloat

    var body: some View {
        Group {
            if let icon = Core.shared.picture(logo.words("icon")) { Image(uiImage: icon).resizable().scaledToFill() } else {
                logo.color("color").overlay {
                    if let brand = logo.words("brand") { Icon(brand: brand, size * 0.58) } else { Text(logo.text("letter")).font(.system(size: size * 0.5, weight: .bold)) }
                }
                .foregroundStyle(.white)
            }
        }
        .frame(width: size, height: size).clipShape(.rect(cornerRadius: size * (logo.words("icon") == nil ? 0.28 : 0.22))).accessibilityHidden(true)
    }
}

struct Wrong: View {
    let text: String
    let look: Look

    var body: some View {
        Text(text).font(.subheadline).foregroundStyle(look.secure.alert).padding(.horizontal, 14).padding(.vertical, 10)
            .background(look.secure.question, in: .rect(cornerRadius: 12)).padding(.top, 12)
            .onAppear { AccessibilityNotification.Announcement(text).post() }
    }
}

/// One question of "Set up every detail", with what it changes below it or, where there is room, beside it.
private struct Steps: View {
    let setup, step: JSON
    let look: Look

    var body: some View {
        GeometryReader { room in
            let wide = room.size.width >= 900
            HStack(spacing: 0) {
                question(wide).frame(maxWidth: wide ? 520 : .infinity)
                if wide { StepPicture(step: step, look: look, big: true).padding(12) }
            }
            .surface(look, look.card, in: .rect(cornerRadius: fit(24)), solid: true)
            .padding(.horizontal, 8).padding(.top, 4).padding(.bottom, 8)
        }
        .background { LinearGradient(colors: look.window, startPoint: .topLeading, endPoint: .bottomTrailing).ignoresSafeArea() }
    }

    private func question(_ wide: Bool) -> some View {
        let (at, groups) = (step.number("at"), step.list("groups"))
        return VStack(spacing: 0) {
            HStack {
                Text(step.text("progress")).font(.footnote).foregroundStyle(look.muted)
                Spacer()
                let close = setup.part("close")
                Button { Doing.run(close) } label: { Icon("close", 20).foregroundStyle(look.text).frame(width: 48, height: 48) }.buttonStyle(Sinks()).accessibilityLabel(close.text("label"))
            }
            .padding(.leading, 20).padding(.trailing, 8)
            HStack(spacing: 4) {
                ForEach(0..<max(1, step.number("count")), id: \.self) { Capsule().fill($0 < at ? look.own.accent.opacity(0.55) : $0 == at ? look.own.accent : look.text.opacity(0.12)).frame(height: 4) }
            }
            .padding(.horizontal, 20).accessibilityHidden(true)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    Text(step.text("title")).font(.system(wide ? .title : .title2, weight: .bold)).foregroundStyle(look.text).padding(.horizontal, 4).accessibilityAddTraits(.isHeader)
                    Text(step.text("note")).font(.subheadline).foregroundStyle(look.muted).padding(.horizontal, 4).padding(.top, 8).padding(.bottom, 16)
                    ForEach(groups.indices, id: \.self) { group(groups[$0]) }
                    if let colour = step.shown("colour") { Colour(colour: colour, look: look) }
                    if let thickness = step.shown("thickness") { Strip(slider: thickness, look: look).padding(.top, 16) }
                    if let error = setup.words("error") { Wrong(text: error, look: look) }
                    if !wide { StepPicture(step: step, look: look, big: false).padding(.top, 24) } else if let next = step.shown("next") {
                        VStack(alignment: .leading, spacing: 4) {
                            Text(next.text("label")).font(.system(.footnote, weight: .semibold))
                            Text(next.text("title")).font(.system(.title3, weight: .medium))
                            Text(next.text("note")).font(.footnote)
                        }
                        .foregroundStyle(look.muted).padding(.horizontal, 4).padding(.top, 32).accessibilityElement(children: .combine)
                    }
                }
                .padding(.horizontal, 16).padding(.top, 20).padding(.bottom, 24)
                .frame(maxWidth: 720).frame(maxWidth: .infinity)
                .modifier(Risen(turn: 0, still: look.still))
            }
            .id(at)
            HStack(spacing: 8) {
                let (back, next) = (step.part("back"), step.part("primary"))
                Button { Doing.run(back) } label: { Icon("chevron-left", 22).foregroundStyle(look.text).frame(width: 48, height: 50) }.buttonStyle(Sinks()).accessibilityLabel(back.text("label"))
                Push(label: next.text("label"), secure: look.own, main: true) { Doing.run(next) }
                if let skip = step.shown("skip") { Push(label: skip.text("label"), secure: look.own) { Doing.run(skip) }.frame(maxWidth: 130) }
            }
            .padding(.horizontal, 16).padding(.vertical, 8).frame(maxWidth: 720)
        }
    }

    @ViewBuilder private func group(_ group: JSON) -> some View {
        let (rows, style) = (group.list("rows"), group.text("style"))
        if !group.text("title").isEmpty { Text(group.text("title")).font(.headline).foregroundStyle(look.text).padding(.leading, 4).padding(.top, 14).padding(.bottom, 8).accessibilityAddTraits(.isHeader) }
        if style == "tile" {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 80), spacing: 8)], spacing: 8) { ForEach(rows.indices, id: \.self) { tile(rows[$0]) } }
        } else {
            Rows(look: look, fill: look.group) {
                ForEach(rows.indices, id: \.self) { at in
                    switch style {
                    case "switch": SettingsRow(row: rows[at].merging(["kind": "switch", "on": rows[at].on("chosen")]) { $1 }, look: look)
                    case "choice": option(rows[at])
                    default:
                        HStack(alignment: .firstTextBaseline, spacing: 10) {
                            Icon("check", 14).foregroundStyle(look.accent)
                            Text(rows[at].text("label")).foregroundStyle(look.muted).frame(maxWidth: .infinity, alignment: .leading)
                            Text(rows[at].text("note")).fontWeight(.medium).foregroundStyle(look.text).multilineTextAlignment(.trailing)
                        }
                        .font(.subheadline).padding(.horizontal, 16).padding(.vertical, 12).accessibilityElement(children: .combine)
                    }
                }
            }
        }
    }

    private func option(_ row: JSON) -> some View {
        let chosen = row.on("chosen")
        return Button { Doing.run(row) } label: {
            HStack(spacing: 11) {
                Circle().strokeBorder(chosen ? look.own.accent : look.muted.opacity(0.6), lineWidth: chosen ? 5 : 1.5).frame(width: 16, height: 16)
                    .background { Circle().fill(look.own.accent.opacity(chosen ? 0.2 : 0)).padding(-3) }
                if let logo = row.shown("logo") { Logo(logo: logo, size: 24) }
                VStack(alignment: .leading, spacing: 2) {
                    Text(row.text("label")).font(.system(.callout, weight: chosen ? .semibold : .regular)).foregroundStyle(look.text)
                    if !row.text("note").isEmpty { Text(row.text("note")).font(.footnote).foregroundStyle(look.muted) }
                }
                .multilineTextAlignment(.leading).frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(.horizontal, 14).padding(.vertical, 12).frame(minHeight: 48)
            .background { LinearGradient(colors: [look.own.accent.opacity(0.12), look.own.accent.opacity(0.04)], startPoint: .leading, endPoint: .trailing).opacity(chosen ? 1 : 0) }
            .contentShape(.rect)
        }
        .buttonStyle(Sinks()).accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private func tile(_ row: JSON) -> some View {
        let chosen = row.on("chosen")
        return Button { Doing.run(row) } label: {
            VStack(spacing: 8) {
                Logo(logo: row.part("logo"), size: 36)
                Text(row.text("label")).font(.system(.caption, weight: chosen ? .semibold : .regular)).foregroundStyle(look.text).multilineTextAlignment(.center)
            }
            .padding(.horizontal, 4).padding(.vertical, 10).frame(maxWidth: .infinity, minHeight: 92)
            .background { LinearGradient(colors: [look.own.accent.opacity(0.16), look.own.accent.opacity(0.05)], startPoint: .top, endPoint: .bottom).opacity(chosen ? 1 : 0) }
            .background(look.group).clipShape(.rect(cornerRadius: fit(12)))
            .overlay(RoundedRectangle(cornerRadius: fit(12)).strokeBorder(chosen ? look.own.accent : .clear, lineWidth: 1.5))
            .overlay(alignment: .topTrailing) { if chosen { Icon("check", 10).foregroundStyle(look.own.onAccent).frame(width: 16, height: 16).background(look.own.accent, in: .circle).padding(6) } }
        }
        .buttonStyle(Sinks()).accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

/// The accent, or the colours of the user's own gradient with their direction.
private struct Colour: View {
    let colour: JSON
    let look: Look
    @Environment(\.dynamicTypeSize) private var type

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            dots(colour.list("swatches"))
            VStack(alignment: .leading, spacing: 12) { editor }.padding(16).background(look.group, in: .rect(cornerRadius: fit(16)))
        }
    }

    @ViewBuilder private var editor: some View {
        if let title = colour.words("title") {
            Text(title).font(.headline).foregroundStyle(look.text).accessibilityAddTraits(.isHeader)
            HStack {
                dots(colour.list("colors")).frame(maxWidth: .infinity, alignment: .leading)
                if let change = colour.shown("change") { Buttons(acts: [change], look: look).fixedSize() }
            }
        }
        let sliders = colour.list("sliders")
        ForEach(sliders.indices, id: \.self) { Strip(slider: sliders[$0], look: look) }
        ForEach(["directions", "schemes"], id: \.self) { name in
            if let set = colour.shown(name) {
                Text(set.text("label")).font(.headline).foregroundStyle(look.text).accessibilityAddTraits(.isHeader)
                LazyVGrid(columns: Array(repeating: GridItem(spacing: 4), count: name == "schemes" ? 2 : type.isAccessibilitySize ? 4 : 8), spacing: 4) {
                    let options = set.list("options")
                    ForEach(options.indices, id: \.self) { at in
                        let (option, chosen) = (options[at], options[at].on("chosen"))
                        Button { Doing.run(option) } label: {
                            Text(option.text("label")).font(.system(.callout, weight: .medium)).foregroundStyle(chosen ? look.own.onAccent : look.text)
                                .frame(maxWidth: .infinity, minHeight: 48).background(chosen ? look.own.accent : look.own.control, in: .rect(cornerRadius: fit(12)))
                        }
                        .buttonStyle(Sinks()).accessibilityLabel(option.words("spoken") ?? option.text("label")).accessibilityAddTraits(chosen ? .isSelected : [])
                    }
                }
            }
        }
    }

    private func dots(_ dots: [JSON]) -> some View {
        Flow(gap: 0) {
            ForEach(dots.indices, id: \.self) { at in
                let chosen = dots[at].on("chosen")
                Button { Doing.run(dots[at]) } label: {
                    Circle().fill(dots[at].color("color")).strokeBorder(look.hairline).frame(width: 28, height: 28)
                        .padding(5).overlay { if chosen { Circle().strokeBorder(look.accent, lineWidth: 2.5) } }.frame(width: 40, height: 48)
                }
                .buttonStyle(Sinks()).accessibilityLabel(dots[at].text("label")).accessibilityAddTraits(chosen ? .isSelected : [])
            }
        }
    }
}

/// A strip of the colours it chooses from. The core answers with the value it took.
private struct Strip: View {
    let slider: JSON
    let look: Look
    @Environment(\.layoutDirection) private var direction

    var body: some View {
        let value = numbers(slider, "value")
        VStack(alignment: .leading, spacing: 2) {
            Text(slider.text("label")).font(.footnote).foregroundStyle(look.muted).accessibilityHidden(true)
            GeometryReader { room in
                let span = room.size.width - 28
                ZStack(alignment: .leading) {
                    Capsule().fill(LinearGradient(colors: (slider["colors"] as? [String] ?? []).map(Color.init(hex:)), startPoint: .leading, endPoint: .trailing)).frame(height: 28)
                    Circle().strokeBorder(.white, lineWidth: 3).background(Circle().fill(.black.opacity(0.35)).padding(-1.5)).frame(width: 25, height: 25).offset(x: 1.5 + span * value)
                }
                .frame(maxHeight: .infinity)
                .contentShape(.rect)
                .gesture(DragGesture(minimumDistance: 0).onChanged { move in
                    let at = (move.location.x - 14) / span
                    set(direction == .rightToLeft ? 1 - at : at)
                })
            }
            .frame(height: 48)
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(slider.text("label")).accessibilityValue("\(Int((value * 100).rounded())) %")
        .accessibilityAdjustableAction { way in set(value + numbers(slider, "step") * (way == .increment ? 1 : -1)) }
    }

    private func set(_ value: CGFloat) { Core.shared.call(slider.part("call").merging(["value": min(1, max(0, value))]) { $1 }) }
}
