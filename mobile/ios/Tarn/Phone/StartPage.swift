// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// A site's icon, its letter tile, or the glyph of a row that is no site.
struct SiteIcon: View {
    let site: Site
    let look: Look
    let size, corner: CGFloat
    var glyph: String?

    var body: some View {
        let letter = (site.icon ?? "").split(separator: ":")
        Group {
            if let picture = Core.shared.picture(site.icon) {
                Image(uiImage: picture).resizable().scaledToFill()
            } else if letter.count == 4, letter[0] == "letter" {
                let fill = Color(hex: String(letter[2]))
                Text(letter[1]).font(.system(size: size * 0.54, weight: .bold)).foregroundStyle(Color(hex: String(letter[3])))
                    .frame(width: size, height: size)
                    .background(LinearGradient(colors: [.clear, .black.opacity(0.14)], startPoint: .top, endPoint: .bottom))
                    .background(fill)
            } else {
                Icon(glyph ?? site.glyph, size * 0.58).foregroundStyle(look.text).frame(width: size, height: size).background(look.field)
            }
        }
        .frame(width: size, height: size)
        .clipShape(.rect(cornerRadius: corner))
        .accessibilityHidden(true)
    }
}

/// The quick links as a grid.
struct Links: View {
    let sites: [Site]
    let look: Look
    let ink: Color
    let size, corner, gap: CGFloat
    let shaded: Bool
    @Environment(\.dynamicTypeSize) private var type

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(spacing: 0), count: type.isAccessibilitySize ? 3 : 4), spacing: 14) {
            ForEach(sites) { site in
                Button(action: site.open) {
                    VStack(spacing: gap) {
                        SiteIcon(site: site, look: look, size: size, corner: corner)
                        Text(site.title).font(.system(.caption, weight: shaded ? .medium : .regular)).foregroundStyle(ink).lineLimit(1).minimumScaleFactor(0.7).dynamicTypeSize(...DynamicTypeSize.accessibility2)
                            .halo(ink, on: shaded)
                    }
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(Sinks())
                .accessibilityHidden(site.held != nil)
                .overlay { if let held = site.held { Held(held: object(held), title: site.title, spoken: site.title, open: site.open) } }
            }
        }
    }
}

extension View {
    /// Sets names in `ink` apart from the backdrop.
    func halo(_ ink: Color, on: Bool = true) -> some View {
        var white: CGFloat = 0
        UIColor(ink).getWhite(&white, alpha: nil)
        return shadow(color: !on ? .clear : white > 0.5 ? .black.opacity(0.4) : .white.opacity(0.8), radius: 1.5, y: 1)
    }
}

/// The local servers a developer may open.
struct Servers: View {
    let servers: JSON
    let look: Look

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(servers.text("title")).font(.system(.footnote, weight: .medium)).foregroundStyle(look.text)
            Buttons(acts: servers.list("acts"), look: look)
        }
        .padding(16)
        .frame(maxWidth: 432, alignment: .leading)
        .surface(look, look.card, in: .rect(cornerRadius: fit(24)))
    }
}

/// What a new tab shows behind the bar: the backdrop and the quick links.
struct StartPage: View {
    let state: PhoneState
    let start: Start
    @State private var high: CGFloat = 0

    var body: some View {
        GeometryReader { room in
            let bar = Measure.below + Measure.button + 18
            let top = max(18, min(room.size.height * 606 / 874, room.size.height - bar - high))
            ZStack(alignment: .top) {
                Ground(look: state.look)
                if !start.lake { Backdrop(state: state, live: Core.shared.screen == "page" && state.field == nil) }
                if start.lake { Lake(size: room.size, names: top + 58, look: state.look) }
                ScrollView {
                    VStack(spacing: 18) {
                        if let note = start.note {
                            HStack(spacing: 8) {
                                Icon(note.glyph, 16)
                                Text(note.note).font(.system(.footnote, weight: .medium))
                            }
                            .foregroundStyle(state.look.addressText)
                            .padding(.horizontal, 14).padding(.vertical, 9)
                            .background(state.look.chip, in: .rect(cornerRadius: fit(18)))
                        }
                        Links(sites: start.tiles, look: state.look, ink: start.ink, size: 58, corner: 15, gap: 7, shaded: true)
                        if state.calendar.at.on("shown") { Agenda(day: state.calendar.at, look: state.look) }
                        if let servers = start.servers?.at { Servers(servers: servers, look: state.look) }
                    }
                    .frame(maxWidth: 432)
                    .padding(.horizontal, 24)
                    .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { high = $0 }
                    .padding(.top, top)
                    .padding(.bottom, bar)
                    .frame(maxWidth: .infinity)
                }
                .scrollIndicators(.hidden)
                .scrollBounceBehavior(.basedOnSize)
            }
        }
    }
}

/// The lake as the core draws it, once for each size and look.
struct Lake: View {
    let size: CGSize
    let names: CGFloat
    let look: Look
    @State private var drawn: UIImage?

    private struct Wanted: Equatable {
        let size: CGSize
        let names: CGFloat
        let look: Look
    }

    var body: some View {
        ZStack { if let drawn { Image(uiImage: drawn).accessibilityHidden(true) } }
            .onChange(of: Wanted(size: size, names: names, look: look), initial: true) { drawn = draw() }
    }

    private func draw() -> UIImage? {
        guard let svg = Core.shared.ask(command("lake", ["width": size.width, "height": size.height, "names": names])) as? String, size.width > 0 else { return nil }
        let lake = Svg(Data(svg.utf8))
        return UIGraphicsImageRenderer(size: size).image { lake.draw(in: $0.cgContext) }
    }
}
