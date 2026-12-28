// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// Names each page of a split above it, with the ways out of it, outlines the one the bar belongs to and moves the edges between them.
struct Panes: View {
    static let edge: CGFloat = 2.5

    let state: PhoneState
    let size: CGSize
    @Binding var spots: [Grower: CGRect]
    let grows: (Grower) -> Void

    var body: some View {
        ZStack(alignment: .topLeading) {
            ForEach(state.panes) { pane in
                let place = Pages.place(pane.place, in: CGRect(origin: .zero, size: size))
                VStack(spacing: 0) {
                    HStack(spacing: 0) {
                        Button { open(pane) } label: {
                            Named(host: pane.address.host, spoken: pane.address.spoken, warned: pane.address.warned, secure: pane.address.secure, look: state.look)
                                .modifier(Spot(on: pane.front, spots: $spots))
                                .opacity(pane.address.host.isEmpty ? 0 : 1).padding(.leading, 44).frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(Sinks(fades: false))
                        .accessibilityAddTraits(pane.front ? .isSelected : [])
                        Menu {
                            ForEach(pane.acts.at.list("acts").map { json($0) }, id: \.self) { said in
                                let act = object(said)
                                Button(act.text("label")) { Doing.run(act) }
                            }
                        } label: { Icon("ellipsis", 18).foregroundStyle(state.look.addressText).frame(width: 44, height: 44) }
                            .accessibilityLabel("Pane Menu")
                    }
                    .frame(height: Pages.name)
                    if let note = pane.note {
                        Button { Core.shared.call(command("activate", ["tab": pane.id])) } label: {
                            Text(note).font(.callout).foregroundStyle(state.look.muted).multilineTextAlignment(.center).padding(24)
                                .frame(maxWidth: .infinity, maxHeight: .infinity).background(state.look.page)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .frame(width: place.width, height: place.height, alignment: .top)
                .overlay { if pane.front { RoundedRectangle(cornerRadius: 12).strokeBorder(state.look.accent, lineWidth: Self.edge).allowsHitTesting(false) } }
                .offset(x: place.minX, y: place.minY)
            }
            Dividers(state: state, area: CGRect(origin: .zero, size: size))
        }
        .frame(width: size.width, height: size.height, alignment: .topLeading)
    }

    /// The address of the page in front does what the one of the bar does.
    private func open(_ pane: Pane) {
        if !pane.front { Core.shared.call(command("activate", ["tab": pane.id])) } else if state.folded { Core.shared.call(command("unfold")) } else if pane.address.warned { Core.shared.go("site") } else {
            grows(.address)
            Core.shared.call(command("field", ["new": false]))
        }
    }

    private struct Spot: ViewModifier {
        let on: Bool
        @Binding var spots: [Grower: CGRect]

        func body(content: Content) -> some View { if on { content.spot(.address, $spots) } else { content } }
    }
}

/// The edges between the panes that lie in `area`.
struct Dividers: View {
    let state: PhoneState
    let area: CGRect

    var body: some View {
        ZStack {
            // A drag lasts only while the edge it moves stays the same view.
            ForEach(["column", "row"], id: \.self) { name in
                if let line = state.dividers.at.list("lines").first(where: { $0.text("divider") == name }) { Divide(line: line, size: area.size, look: state.look) }
            }
        }
        .frame(width: area.width, height: area.height).offset(x: area.minX, y: area.minY)
    }
}

/// The edge between panes: a drag moves it, a double tap makes both sides alike.
private struct Divide: View {
    let line: JSON
    let size: CGSize
    let look: Look

    var body: some View {
        let share = (line["line"] as? [Double] ?? [0, 0, 0, 0]).map { CGFloat($0) }
        let column = line.text("divider") == "column"
        let at = column ? share[0] : share[1]
        Capsule().fill(look.muted).frame(width: column ? 4 : 36, height: column ? 36 : 4)
            .frame(width: 24, height: 24).frame(width: column ? 24 : share[2] * size.width, height: column ? share[3] * size.height : 24)
            .contentShape(.rect)
            .position(x: (share[0] + share[2] / 2) * size.width, y: (share[1] + share[3] / 2) * size.height)
            .gesture(DragGesture(minimumDistance: 2).onChanged { move in resize(column ? move.location.x / size.width : move.location.y / size.height) })
            .simultaneousGesture(TapGesture(count: 2).onEnded { Core.shared.call(command("split", ["act": "even"])) })
            .accessibilityElement()
            .accessibilityLabel(column ? "Column divider" : "Row divider")
            .accessibilityValue("\(Int((at * 100).rounded()))%")
            .accessibilityAdjustableAction { resize(at + ($0 == .increment ? 0.1 : -0.1)) }
    }

    private func resize(_ share: CGFloat) { Core.shared.call(command("split", ["act": "resize", "divider": line.text("divider"), "share": share])) }
}
