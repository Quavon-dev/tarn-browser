// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// What a new tab shows beside the sidebar: the backdrop beneath everything, one search field and the quick links.
struct WideStart: View {
    let state: PhoneState
    let start: Start
    let size: CGSize
    /// The room beside the sidebar and below the toolbar.
    let area: CGRect
    let hidden: CGFloat
    @Binding var spots: [Grower: CGRect]
    let grows: (Grower) -> Void
    @State private var high: CGFloat = 0
    @State private var over = false
    @ScaledMetric(relativeTo: .body) private var tall: CGFloat = 54

    var body: some View {
        let look = state.look
        let width = min(560, area.width - 48)
        let top = max(area.minY + 12, min(size.height * 928 / 1512, size.height - tall - 130))
        let links = max(top + tall + 14, min(size.height * 1157 / 1512, area.maxY - high))
        ZStack(alignment: .topLeading) {
            Ground(look: look)
            if start.lake { Lake(size: size, names: links + 50, look: look) } else { Backdrop(state: state, live: Core.shared.screen == "page" && state.field == nil) }
            ScrollView {
                VStack(spacing: 16) {
                    Flow(gap: 12, middle: true) {
                        ForEach(start.tiles) { tile($0) }
                        if start.editable, over { add }
                    }
                    if let note = start.note {
                        HStack(spacing: 8) {
                            Icon(note.glyph, 16)
                            Text(note.note).font(.system(.footnote, weight: .medium))
                        }
                        .foregroundStyle(look.addressText).padding(.horizontal, 14).padding(.vertical, 9).background(look.chip, in: .rect(cornerRadius: fit(18)))
                    }
                    if state.calendar.at.on("shown"), state.tablet?.sidebar != true { Agenda(day: state.calendar.at, look: look).frame(maxWidth: 432) }
                    if let servers = start.servers?.at { Servers(servers: servers, look: look) }
                }
                .padding(.horizontal, 24).padding(.vertical, 4)
                .frame(maxWidth: .infinity)
                .contentShape(.rect)
                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { high = $0 }
            }
            .scrollBounceBehavior(.basedOnSize).scrollIndicators(.hidden)
            .onHover { over = $0 }
            .frame(width: area.width, height: max(0, area.maxY - links))
            .offset(x: area.minX, y: links)
            Button {
                grows(.start)
                Core.shared.call(command("field", ["new": false]))
            } label: {
                HStack(spacing: 14) {
                    Icon("search", 19).foregroundStyle(look.text)
                    Text("Search or enter address").font(.body).foregroundStyle(look.muted).lineLimit(1)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 20)
                .frame(width: width, height: tall)
                .background { SearchEffect(look: look, corner: tall / 2).clipShape(.capsule) }
                .surface(look, look.bar, in: .capsule, shown: hidden < 0.5)
            }
            .buttonStyle(Sinks())
            .opacity(1 - part(hidden, 0, 0.15))
            .spot(.start, $spots)
            .offset(x: area.midX - width / 2, y: top)
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
    }

    private func tile(_ site: Site) -> some View {
        face(site.title) { SiteIcon(site: site, look: state.look, size: 46, corner: 13).shadow(color: .black.opacity(0.2), radius: 3, y: 2) }
            .accessibilityHidden(true)
            .overlay { Held(held: object(site.held ?? "{}"), title: site.title, spoken: site.title, open: site.open) }
    }

    private var add: some View {
        Button { Core.shared.go("quickLink") } label: {
            face("Add") { Icon("plus", 20).foregroundStyle(start.ink).frame(width: 46, height: 46).background(start.ink.opacity(0.2), in: .rect(cornerRadius: fit(13))) }
        }
        .buttonStyle(Sinks()).accessibilityLabel("Add Quick Link")
    }

    private func face(_ name: String, @ViewBuilder _ icon: () -> some View) -> some View {
        VStack(spacing: 7) {
            icon()
            Text(name).font(.system(.footnote, weight: .semibold)).foregroundStyle(start.ink).lineLimit(1).dynamicTypeSize(...DynamicTypeSize.accessibility1).halo(start.ink)
        }
        .padding(.horizontal, 6)
        .frame(minWidth: 78, maxWidth: 112)
        .fixedSize(horizontal: true, vertical: false)
    }
}
