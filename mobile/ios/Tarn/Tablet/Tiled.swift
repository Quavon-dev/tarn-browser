// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// What lies on the pages of a split beside a sidebar: the frame around the one in front, the edges between them, the
/// address of the one whose top is touched or under the pointer, and where a tab in the hand would go.
struct Tiled: View {
    let state: PhoneState
    let tablet: Tablet
    /// Where the pages lie.
    let area: CGRect
    /// The pane whose address shows.
    let named: String?
    let grows: (Grower) -> Void
    @Binding var spots: [Grower: CGRect]
    @State private var zone: (label: String, share: [CGFloat])?
    @Environment(\.accessibilityVoiceOverEnabled) private var spoken

    var body: some View {
        let (look, corner) = (state.look, tablet.style.corner)
        ZStack(alignment: .topLeading) {
            ForEach(state.panes) { pane in
                let place = Pages.place(pane.place, in: area, gap: tablet.style.panes)
                ZStack(alignment: .top) {
                    if let note = pane.note {
                        Button { Core.shared.call(command("activate", ["tab": pane.id])) } label: {
                            Text(note).font(.subheadline).foregroundStyle(look.muted).multilineTextAlignment(.center).padding(24)
                                .frame(maxWidth: .infinity, maxHeight: .infinity).background(look.page, in: .rect(cornerRadius: corner))
                        }
                        .buttonStyle(.plain)
                    }
                    if pane.front { RoundedRectangle(cornerRadius: corner).strokeBorder(look.accent, lineWidth: Panes.edge).allowsHitTesting(false).accessibilityHidden(true) }
                    if spoken || named == pane.id, !pane.address.host.isEmpty, Carry.shared.tab == nil { address(pane).padding(.top, 9).padding(.horizontal, 12).transition(look.still ? .opacity : .offset(y: -12).combined(with: .opacity)) }
                }
                .frame(width: place.width, height: place.height, alignment: .top)
                .offset(x: place.minX, y: place.minY)
            }
            Dividers(state: state, area: area)
            if Carry.shared.tab != nil {
                Zones { zone = $0 }.frame(width: area.width, height: area.height).offset(x: area.minX, y: area.minY)
                if let zone { aim(zone, corner: corner) }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .animation(motion(look.still), value: named)
        .animation(motion(look.still), value: zone?.share)
        .onChange(of: Carry.shared.tab == nil) { zone = nil }
    }

    private func aim(_ zone: (label: String, share: [CGFloat]), corner: CGFloat) -> some View {
        let shape = RoundedRectangle(cornerRadius: corner)
        let place = Pages.place(zone.share, in: area, gap: 0)
        return shape.fill(state.look.accent.opacity(0.18)).overlay(shape.strokeBorder(state.look.accent, lineWidth: Panes.edge))
            .overlay { Text(zone.label).font(.system(.subheadline, weight: .medium)).foregroundStyle(state.look.addressText).padding(.horizontal, 16).padding(.vertical, 9).background(state.look.chip, in: .capsule) }
            .padding(4)
            .frame(width: place.width, height: place.height).offset(x: place.minX, y: place.minY)
            .allowsHitTesting(false).accessibilityHidden(true)
    }

    /// The address of a pane, on the opaque fill of security information.
    private func address(_ pane: Pane) -> some View {
        Named(host: pane.address.host, spoken: pane.address.spoken, warned: pane.address.warned, secure: pane.address.secure, look: state.look, tall: Side.field)
            .frame(maxWidth: 420)
            .overlay {
                let held: JSON = ["tab": pane.id]
                Grip(title: pane.address.host, spoken: pane.address.spoken, chosen: pane.front, hold: .tab(pane.id), icon: tablet.tabs[pane.id]?.site, menu: { Doing.menu(held, tablet.tabs[pane.id]?.site.title ?? "") }, acts: { Doing.acts(held, tablet.tabs[pane.id]?.site.title ?? "") }) {
                    Core.shared.call(command("activate", ["tab": pane.id]))
                    if pane.address.warned { return Core.shared.go("site") }
                    grows(.address)
                    Core.shared.call(command("field", ["new": false]))
                }
            }
    }
}

/// Takes a tab let go over the pages; the core says where it would lie.
private struct Zones: UIViewRepresentable {
    let aim: ((label: String, share: [CGFloat])?) -> Void

    final class Room: UIView, UIDropInteractionDelegate {
        var shown: Zones?
        private var taken = false

        private func leave() {
            shown?.aim(nil)
            if taken { Carry.shared.leaves() }
            taken = false
        }

        private func split(_ act: String, _ session: any UIDropSession) -> JSON? {
            guard case .tab(let tab) = session.localDragSession?.items.first?.localObject as? Grip.Hold, bounds.width > 0, bounds.height > 0 else { return nil }
            let at = session.location(in: self)
            return command("split", ["act": act, "tab": tab, "x": at.x / bounds.width, "y": at.y / bounds.height])
        }

        func dropInteraction(_: UIDropInteraction, sessionDidUpdate session: any UIDropSession) -> UIDropProposal {
            guard let over = split("over", session).flatMap({ Core.shared.ask($0) }) as? JSON, let place = over["place"] as? [Double], place.count == 4 else {
                leave()
                return UIDropProposal(operation: .cancel)
            }
            taken = true
            Carry.shared.stays()
            shown?.aim((over.text("label"), place.map { CGFloat($0) }))
            return UIDropProposal(operation: .move)
        }

        func dropInteraction(_: UIDropInteraction, sessionDidExit _: any UIDropSession) { leave() }

        func dropInteraction(_: UIDropInteraction, performDrop session: any UIDropSession) { if let drop = split("drop", session) { Core.shared.call(drop) } }
    }

    func makeUIView(context _: Context) -> Room {
        let room = Room()
        room.addInteraction(UIDropInteraction(delegate: room))
        return room
    }

    func updateUIView(_ room: Room, context _: Context) { room.shown = self }
}
