// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// The buttons a sheet grows from.
enum Grower { case plus, address, menu, trail, downloads, start }

/// How far a motion at `progress` is in its part from `start` to `end`.
func part(_ progress: CGFloat, _ start: CGFloat, _ end: CGFloat) -> CGFloat {
    min(1, max(0, (progress - start) / (end - start)))
}

/// The bar over the page. `fold` runs to 1, where only the address is left at the lower edge, `hidden`
/// to 1 while the sheet is open; `lent` is the button it grew from, which is gone as long as it is there.
struct Bar: View {
    let state: PhoneState
    let fold: CGFloat
    let hidden: CGFloat
    let lent: Grower?
    /// Whether something lies over it, so that nothing of it is read out.
    let covered: Bool
    @Binding var spots: [Grower: CGRect]
    let grows: (Grower) -> Void
    @Environment(\.accessibilityReduceTransparency) private var unclear
    @Environment(\.colorSchemeContrast) private var contrast

    var body: some View {
        let look = state.look
        let water = state.start?.lake == true && state.panes.isEmpty && look.glass && !unclear && contrast != .increased
        Together {
            ZStack(alignment: .bottom) {
                Color.clear.frame(height: Measure.covered).allowsHitTesting(false)
                // Glass in a container is read out also where it is hidden, so it goes once it is out of sight.
                if hidden < 1 || !covered {
                    HStack {
                        end(first: true)
                        Spacer()
                        if state.bare, state.panes.isEmpty, let address = state.address { pill(address, tall: Measure.button).opacity(lent == .address ? 0 : 1) } else {
                            Holds(name: "New Burner Tab", tap: {
                                grows(.plus)
                                Core.shared.call(command("newTab"))
                            }, hold: state.burner ? { Core.shared.call(command("burner")) } : nil) {
                                Group {
                                    if state.bare {
                                        HStack(spacing: 10) {
                                            Icon("search", 18)
                                            Text("Search").font(.subheadline).dynamicTypeSize(...DynamicTypeSize.accessibility1).frame(maxWidth: .infinity, alignment: .leading)
                                        }
                                        .padding(.horizontal, 16)
                                    } else { Icon("plus", 20) }
                                }
                                .foregroundStyle(water ? .white : look.text).frame(width: state.bare ? nil : 104, height: Measure.button)
                                .surface(look, look.bar, in: .capsule, shown: lent != .plus && hidden < 0.5, water: water)
                            }
                            .accessibilityLabel("New Tab")
                            .spot(.plus, $spots)
                            .opacity(lent == .plus ? 0 : 1)
                        }
                        Spacer()
                        end(first: false)
                    }
                    .accessibilityElement(children: .contain)
                    .padding(.horizontal, 22)
                    .frame(maxWidth: 560)
                    .contentShape(.interaction, .rect)
                    .padding(.bottom, Measure.below)
                    .offset(y: fold * (Measure.below + Measure.button))
                    .opacity((1 - fold) * (1 - part(hidden, 0, 0.6)))
                    .allowsHitTesting(fold == 0)
                    .accessibilityHidden(covered || fold > 0)
                    .transition(.identity)
                }
                // The pages of a split carry their own.
                if let address = state.address, state.panes.isEmpty, !state.bare || fold > 0 {
                    pill(address, tall: Measure.pill).padding(.bottom, fold > 0.5 ? 22 : Measure.below + Measure.above).opacity(state.bare ? fold : 1).accessibilityHidden(covered)
                }
            }
        }
    }

    private func pill(_ address: Address, tall: CGFloat) -> some View {
        let glass = address.glass && address.secure && !address.warned
        return HStack(spacing: 0) {
            // A page with no site of its own has nothing to say here.
            if address.warned || address.secure {
                Button { Core.shared.go("site") } label: {
                    Icon(address.warned ? "shield-alert" : "lock", address.warned ? 15 : 13).foregroundStyle(address.warned ? state.look.addressWarning : state.look.addressText)
                        .padding(.trailing, 6).frame(minWidth: 44, maxHeight: .infinity, alignment: .trailing)
                }
                // A finger needs more room than the pill gives the shield.
                .padding(.leading, address.warned ? -10 : -12)
                .buttonStyle(Sinks(fades: false))
                .accessibilityLabel(state.shield)
            }
            Holds(name: "Page History", fades: false, tap: {
                if fold > 0.5 { Core.shared.call(command("unfold")) } else {
                    grows(.address)
                    Core.shared.call(command("field", ["new": false]))
                }
            }, hold: state.back || state.forward ? {
                grows(.address)
                Core.shared.go("pageHistory")
            } : nil) {
                HStack(spacing: 6) {
                    if let mode = state.mode { Icon(mode.glyph, 13).foregroundStyle(state.look.addressText) }
                    Text(address.host).keepsEnd(of: address.host).foregroundStyle(address.warned ? state.look.addressWarning : state.look.addressText)
                    if state.loading { Turning(still: state.look.still).foregroundStyle(state.look.addressText) }
                }
                .font(.system(.footnote, weight: .medium))
                .lineLimit(1)
                .padding(.leading, address.warned || address.secure ? 0 : 13).padding(.trailing, 13)
                .padding(.vertical, 4)
                .frame(minWidth: 44, maxWidth: tall > Measure.pill ? .infinity : nil, minHeight: tall)
                .padding(.vertical, 10)
            }
            .accessibilityLabel(address.spoken)
            .accessibilityValue(state.loading ? "Loading" : "")
            .modifier(Along(back: state.back, forward: state.forward))
        }
        .fixedSize(horizontal: false, vertical: true)
        .dynamicTypeSize(...DynamicTypeSize.accessibility3)
        .padding(.vertical, -10)
        .accessibilityElement(children: .contain)
        .surface(state.look, state.look.address, in: .capsule, solid: !glass, shown: hidden < 0.5)
        .spot(.address, $spots)
        .frame(maxWidth: 320)
        .opacity(1 - part(hidden, 0, 0.4))
    }

    private func turn(_ side: String) {
        if let beside = Neighbour(Core.shared.call(command("beside")), side) { Core.shared.call(command("activate", ["tab": beside.tab])) }
    }

    @ViewBuilder private func end(first: Bool) -> some View {
        if first != state.leftHanded {
            Button { Core.shared.go("tabs") } label: { Cards(picture: Core.shared.picture(state.picture), look: state.look).frame(width: Measure.button, height: Measure.button) }
                .buttonStyle(Sinks())
                .accessibilityLabel(state.tabs)
                .accessibilityAction(named: "Next Tab") { turn("next") }
                .accessibilityAction(named: "Previous Tab") { turn("previous") }
        } else if state.address != nil {
            Holds(name: "Share", tap: {
                grows(.menu)
                Core.shared.go("menu")
            }, hold: state.shares ? { Core.shared.call(command("share")) } : nil) {
                Icon("chevron-up", 20).foregroundStyle(state.look.text)
                    .frame(width: Measure.button, height: Measure.button)
                    .surface(state.look, state.look.bar, in: .circle, shown: hidden < 0.5)
            }
            .accessibilityLabel("Page menu")
            .spot(.menu, $spots)
        } else {
            Color.clear.frame(width: Measure.button, height: Measure.button)
        }
    }
}

/// Goes along the tab's history without the swipe that does so on the address.
private struct Along: ViewModifier {
    let back, forward: Bool

    func body(content: Content) -> some View {
        switch (back, forward) {
        case (false, false): content
        case (true, false): content.accessibilityAction(named: "Back", goBack)
        case (false, true): content.accessibilityAction(named: "Forward", goForward)
        case (true, true): content.accessibilityAction(named: "Back", goBack).accessibilityAction(named: "Forward", goForward)
        }
    }

    private func goBack() { Core.shared.call(command("pageBack")) }
    private func goForward() { Core.shared.call(command("forward")) }
}

/// Shows that the page loads: an open ring, which rests with Reduce Motion.
private struct Turning: View {
    let still: Bool
    @State private var round = false

    var body: some View {
        Circle().trim(from: 0, to: 0.75).stroke(style: StrokeStyle(lineWidth: 1.75, lineCap: .round))
            .frame(width: 10.25, height: 10.25).padding(0.875)
            .rotationEffect(.degrees(round ? 360 : 0))
            .animation(still ? nil : .linear(duration: 0.9).repeatForever(autoreverses: false), value: round)
            .onAppear { round = true }
            .accessibilityHidden(true)
    }
}

/// The open tab as a card on another.
private struct Cards: View {
    let picture: UIImage?
    let look: Look

    var body: some View {
        ZStack {
            card(.white).rotationEffect(.degrees(-10)).offset(x: -4)
            card(.white).overlay {
                Group {
                    if let picture { Image(uiImage: picture).resizable().scaledToFill() } else { LinearGradient(colors: [look.page, look.accent], startPoint: .top, endPoint: .bottom) }
                }
                .frame(width: 26, height: 32, alignment: .top)
                .clipShape(.rect(cornerRadius: 5))
            }
        }
    }

    private func card(_ fill: Color) -> some View {
        RoundedRectangle(cornerRadius: 7).fill(fill).frame(width: 30, height: 36).shadow(color: .black.opacity(0.25), radius: 2, y: 1)
    }
}

extension View {
    /// Notes where a button is, for the sheet to grow from.
    func spot(_ grower: Grower, _ spots: Binding<[Grower: CGRect]>) -> some View {
        onGeometryChange(for: CGRect.self) { $0.frame(in: .named(PhoneView.space)) } action: { spots.wrappedValue[grower] = $0 }
    }
}
