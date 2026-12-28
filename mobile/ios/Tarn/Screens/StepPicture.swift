// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// What a step of "Set up every detail" changes, drawn from the choices so far on a softly lit stage.
struct StepPicture: View {
    let step: JSON
    let look: Look
    let big: Bool

    var body: some View {
        let picture = step.part("stage")
        VStack(spacing: 24) {
            switch picture.text("kind") {
            case "search", "field": field(picture)
            case "start":
                TarnMark(size: big ? 56 : 44)
                HStack(spacing: 12) {
                    let pins = Array(picture.list("pins").prefix(4))
                    ForEach(pins.indices, id: \.self) { chip(pins[$0]) }
                }
            case "checks":
                Text(picture.text("title")).font(.system(size: big ? 26 : 20, weight: .semibold)).foregroundStyle(look.text).multilineTextAlignment(.center)
                checks(picture.list("rows"))
            case "card":
                if let card = step.shown("card") {
                    ShieldCard(faces: card.part("faces"), still: look.still, turns: true).frame(width: 360 * (big ? 1 : 0.8))
                }
                HStack(spacing: 12) {
                    TarnMark(size: 28)
                    Text(picture.text("title")).font(.system(size: 20, weight: .semibold)).foregroundStyle(look.text)
                }
            default: SmallWindow(window: picture, look: look, width: big ? 420 : 300)
            }
            if case let note = step.text("preview"), !["checks", "card"].contains(picture.text("kind")) {
                let quiet = picture.shown("logo") != nil
                Text(note).font(.system(size: 12, weight: quiet ? .regular : .medium)).foregroundStyle(quiet ? look.muted : look.text).padding(.horizontal, 12).padding(.vertical, 4)
                    .background(quiet ? .clear : look.own.control, in: .capsule)
            }
        }
        .dynamicTypeSize(.large)
        .padding(.vertical, 28).padding(.horizontal, 8)
        .frame(maxWidth: .infinity, maxHeight: big ? .infinity : nil)
        .background {
            GeometryReader { room in
                look.text.opacity(0.03)
                EllipticalGradient(colors: [look.accent.opacity(0.14), look.accent.opacity(0)], center: .center, startRadiusFraction: 0, endRadiusFraction: 0.3)
                    .frame(width: room.size.width * 2.4, height: room.size.height * 1.6).position(x: room.size.width / 2, y: room.size.height * 0.3)
            }
        }
        .clipShape(.rect(cornerRadius: fit(20)))
        .animation(look.still ? nil : .easeInOut(duration: 0.25), value: json(picture))
        .accessibilityElement(children: picture.text("kind") == "card" ? .contain : .ignore)
        .accessibilityHidden(picture.text("kind") != "card")
    }

    private func field(_ picture: JSON) -> some View {
        HStack(spacing: 12) {
            if let logo = picture.shown("logo") { Logo(logo: logo, size: 22) } else { Icon("search", 16).foregroundStyle(look.muted) }
            Text(picture.text("text")).font(.system(size: 14)).foregroundStyle(look.muted).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
            if picture.shown("logo") != nil { Icon("search", 16).foregroundStyle(look.muted) }
        }
        .padding(.horizontal, 16).frame(maxWidth: big ? 400 : 290).frame(height: big ? 52 : 44)
        .background { Capsule().fill(look.group).shadow(color: .black.opacity(0.2), radius: 9, y: 6) }
        .overlay(Capsule().strokeBorder(look.hairline))
    }

    private func chip(_ logo: JSON) -> some View {
        Logo(logo: logo, size: 22).frame(width: 40, height: 40)
            .background { RoundedRectangle(cornerRadius: 12).fill(look.group).shadow(color: .black.opacity(0.2), radius: 6, y: 4) }
            .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(look.hairline))
    }

    private func checks(_ rows: [JSON]) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(rows.indices, id: \.self) { at in
                let on = rows[at].on("on")
                HStack(spacing: 8) {
                    if on { Icon("check", 14).foregroundStyle(look.accent) } else { Text("–").frame(width: 14) }
                    Text(rows[at].text("label"))
                }
                .font(.system(size: 12)).foregroundStyle(on ? look.text : look.muted)
            }
        }
        .padding(12).frame(width: big ? 340 : 280, alignment: .leading)
        .background(look.group, in: .rect(cornerRadius: fit(12)))
    }
}

/// Tarn's window at a small scale: its toolbar, address field, pinned tiles and tabs.
private struct SmallWindow: View {
    let window: JSON
    let look: Look
    let width: CGFloat

    var body: some View {
        let (margin, tabs) = (CGFloat(window.number("margin")) * 0.7, window.list("tabs"))
        let shape = RoundedRectangle(cornerRadius: fit(16))
        Group {
            if window.on("top") {
                VStack(spacing: 4) {
                    HStack(spacing: 4) {
                        pins(3, 28, 22)
                        ForEach(tabs.indices, id: \.self) { tab(tabs[$0], $0).frame(maxWidth: .infinity) }
                    }
                    .padding(.horizontal, 8)
                    HStack(spacing: 8) {
                        steering
                        field
                    }
                    .padding(.horizontal, 8)
                    page.padding(margin)
                }
            } else {
                HStack(spacing: 0) {
                    let side = width * 0.3
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 8) {
                            Icon("sidebar", 11)
                            Spacer(minLength: 0)
                            steering
                        }
                        .foregroundStyle(look.muted)
                        field
                        let tile = ((side - 24) / 3).rounded(.down)
                        LazyVGrid(columns: Array(repeating: GridItem(.fixed(tile), spacing: 4), count: 3), alignment: .leading, spacing: 4) { pins(6, tile, tile) }.padding(.top, 4)
                        HStack(spacing: 4) {
                            Icon("plus", 11)
                            Text("New tab").font(.system(size: 10))
                        }
                        .foregroundStyle(look.muted).padding(.horizontal, 4).frame(height: 20)
                        ForEach(tabs.indices, id: \.self) { tab(tabs[$0], $0) }
                        Spacer(minLength: 0)
                        HStack(spacing: 0) {
                            Icon("circle-arrow-down", 11).foregroundStyle(look.muted)
                            Text("Home").font(.system(size: 10, weight: .semibold)).frame(maxWidth: .infinity)
                            Text("P").font(.system(size: 8)).frame(width: 14, height: 14).background(look.own.control, in: .circle)
                        }
                        .foregroundStyle(look.text).padding(.horizontal, 4)
                    }
                    .lineLimit(1).padding(8).frame(width: side)
                    page.padding(margin).padding(.leading, min(margin, 4) - margin)
                }
            }
        }
        .padding(.top, 8)
        .frame(width: width, height: width * 0.68)
        .background(LinearGradient(colors: look.window, startPoint: .topLeading, endPoint: .bottomTrailing))
        .clipShape(shape)
        .background { shape.fill(.black.opacity(look.light ? 0.22 : 0.55)).padding(10).blur(radius: 22).offset(y: 22) }
        .overlay(shape.strokeBorder(look.hairline))
    }

    private var steering: some View {
        ForEach(["chevron-left", "chevron-right", "reload"], id: \.self) { Icon($0, 11).foregroundStyle(look.muted) }
    }

    private var field: some View {
        HStack(spacing: 4) {
            Icon("shield", 10).foregroundStyle(look.accent)
            Text(window.text("host")).font(.system(size: 10)).foregroundStyle(look.muted).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 8).frame(height: 22).background(look.own.control, in: .capsule).overlay(Capsule().strokeBorder(look.hairline))
    }

    private var shown: JSON { window.list("tabs").dropFirst(window.number("active")).first ?? [:] }

    private func pins(_ most: Int, _ wide: CGFloat, _ high: CGFloat) -> some View {
        let pins = Array(window.list("pins").prefix(most))
        return ForEach(pins.indices, id: \.self) { at in
            Logo(logo: pins[at], size: 14).frame(width: wide, height: high)
                .background(look.own.control, in: .rect(cornerRadius: fit(7))).overlay(RoundedRectangle(cornerRadius: fit(7)).strokeBorder(look.hairline))
        }
    }

    private func tab(_ tab: JSON, _ at: Int) -> some View {
        let front = at == window.number("active")
        return HStack(spacing: 4) {
            Logo(logo: tab.part("logo"), size: 12)
            Text(tab.text("label")).font(.system(size: 10)).foregroundStyle(front ? look.text : look.muted).lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 4).frame(height: 20).background(front ? look.own.control : .clear, in: .rect(cornerRadius: 5))
    }

    private var page: some View {
        let corner = min(fit(16), CGFloat(window.number("margin")) * 2) * 0.7
        return SamplePage(tab: shown, mail: window.number("active") == 0)
            .clipShape(.rect(cornerRadius: corner))
            .overlay { if window.number("margin") > 0 { RoundedRectangle(cornerRadius: corner).strokeBorder(look.hairline) } }
    }
}

/// A sample page in its site's own colours: an inbox or a document.
private struct SamplePage: View {
    let tab: JSON
    let mail: Bool

    var body: some View {
        let ink = Color(hex: "#202124")
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Logo(logo: tab.part("logo"), size: 14)
                Text(tab.text("label")).font(.system(size: 10, weight: .bold)).foregroundStyle(ink)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 12).frame(height: 26).background(Color(hex: mail ? "#f6f8fc" : "#ffffff"))
            if mail {
                let mails = [("Mia Chen", "#1a73e8", true), ("Flights", "#188038", true), ("Jonas", "#e37400", false), ("Team lunch", "#9334e6", false), ("Receipts", "#5f6368", false)]
                ForEach(mails, id: \.0) { from, color, unread in
                    HStack(spacing: 8) {
                        Circle().fill(Color(hex: color)).frame(width: 14, height: 14)
                        Text(from).font(.system(size: 9, weight: unread ? .bold : .regular)).foregroundStyle(ink).frame(width: 64, alignment: .leading)
                        line(0.8, unread ? "#5f6368" : "#dadce0")
                    }
                    .padding(.horizontal, 12).frame(height: 26).overlay(alignment: .bottom) { Color(hex: "#f1f3f4").frame(height: 1) }
                }
                Spacer(minLength: 0)
            } else {
                VStack(alignment: .leading, spacing: 8) {
                    Text(tab.text("label")).font(.system(size: 14, weight: .bold)).foregroundStyle(ink)
                    Text("Saturday · Lake Tarn").font(.system(size: 9)).foregroundStyle(Color(hex: "#5f6368"))
                    ForEach([0.95, 0.85, 0.9, 0.6], id: \.self) { line($0, "#dadce0") }
                    Spacer(minLength: 0)
                }
                .lineLimit(1).padding(16).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                .background { Color.white.shadow(color: .black.opacity(0.2), radius: 2, y: 1) }
                .padding(.horizontal, 20).padding(.top, 12)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .background(Color(hex: mail ? "#ffffff" : "#f1f3f4"))
    }

    private func line(_ share: CGFloat, _ color: String) -> some View {
        GeometryReader { Capsule().fill(Color(hex: color)).frame(width: $0.size.width * share) }.frame(height: 4)
    }
}
