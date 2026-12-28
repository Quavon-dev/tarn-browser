// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// Whatever the core asks or warns of, over the page and above the bar.
struct CardLayer: View {
    let state: PhoneState
    /// Whether the site card is open.
    let site: Bool
    let still: Bool
    let size: CGSize
    /// What the status bar hides, and the bar.
    let top, covered: CGFloat
    /// How tall what plays stands above the bar.
    let above: CGFloat
    /// What the keyboard hides.
    let keyboard: CGFloat
    /// Where the page asking lies in a split.
    let pane: CGRect?
    /// Whether the site card hangs from the address, at the top of the page.
    var hangs = false
    /// Where the address lies above the page.
    var field: CGRect?

    /// What a screen reader read when a card came over it.
    @State private var before: Before?
    /// How tall the notice stands, which a card beside it leaves free.
    @State private var said: CGFloat = 0
    @Environment(\.verticalSizeClass) private var height
    @Environment(\.dynamicTypeSize) private var type

    private struct Before {
        let tab: String?
        weak var element: AnyObject?
    }

    /// They stand in place of the page.
    private static let standing: Set = ["certificate", "https", "blocked"]
    static func stands(_ card: JSON) -> Bool { standing.contains(card.text("kind")) }

    var body: some View {
        let prompts = state.prompts.at
        // Of a page that did not open nothing is said over another screen.
        let plain = Core.shared.screen == "page"
        let card = prompts.shown("card").flatMap { plain || site || !Self.stands($0) ? $0 : nil }
        let stands = card.map(Self.stands) ?? false
        let asks = card != nil && !(stands && site)
        let told = prompts.shown("notice")
        let home = pane ?? CGRect(origin: .zero, size: size)
        // On a low screen what dims the bar takes its room.
        let low = height == .compact && !stands && (card != nil || site) ? size.height - 20 : min(home.maxY, size.height - covered)
        let below = keyboard > 0 && (asks || told != nil) ? keyboard + 12 : size.height - low + (above > 0 && card == nil && !site ? above + 8 : 0)
        let tallest = size.height - max(top, pane?.minY ?? 0) - below - 8
        let over = asks || site && (card == nil || stands)
        let taken = told == nil ? 0 : said + 8
        ZStack(alignment: .bottom) {
            if stands { state.look.page.frame(width: home.width - (state.panes.isEmpty ? 0 : 2 * Panes.edge), height: max(0, low - home.minY)).position(x: home.midX, y: (home.minY + low) / 2) } else if card != nil { Color.black.opacity(0.13).contentShape(.rect) }
            if site, card == nil || stands {
                Color.black.opacity(0.13).contentShape(.rect).onTapGesture { Core.shared.go("page") }.accessibilityLabel("Close").accessibilityAddTraits(.isButton)
            }
            VStack(spacing: 8) {
                if card == nil, !site {
                    if plain, let trouble = state.trouble { Strip(text: trouble.text, tint: state.look.secure.alert, glyph: "triangle-alert", buttons: trouble.buttons, about: trouble.text, look: state.look, tallest: tallest) }
                    ForEach(prompts.list("held").map { json($0) }, id: \.self) { HeldCard(held: object($0), look: state.look, tallest: tallest) }
                }
                if let told {
                    Notice(notice: told, look: state.look, tallest: over ? tallest / 2 : tallest).id(told.number("id"))
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { said = $0 }
                }
                if let card, asks { Question(card: card, look: state.look, tallest: tallest - taken, over: !stands).id(card.text("id")) }
                if site, !hangs, card == nil || stands { SiteCard(state: state, tallest: tallest - taken) }
            }
            .frame(maxWidth: min(432, home.width - 24))
            .padding(.horizontal, 12)
            .padding(.bottom, below)
            .offset(x: home.midX - size.width / 2)
            .transition(still ? .opacity : .offset(y: 28).combined(with: .opacity))
            if site, hangs, card == nil || stands {
                let wide = min(type.isAccessibilitySize ? 560 : 368, home.width - 24)
                SiteCard(state: state, tallest: size.height - home.minY - 28 - (told == nil ? 0 : below + taken)).frame(width: wide)
                    .padding(.leading, max(home.minX + 12, min(field?.maxX ?? 0, home.maxX - 12) - wide)).padding(.top, max(home.minY, top) + 12)
                    .frame(width: size.width, height: size.height, alignment: .topLeading)
                    .transition(still ? .opacity : .offset(y: -20).combined(with: .opacity))
            }
        }
        .frame(width: size.width, height: size.height, alignment: .bottom)
        .onChange(of: asks || site) { _, over in
            if over { return before = Before(tab: state.tab, element: UIAccessibility.focusedElement(using: .notificationVoiceOver) as AnyObject?) }
            let left = before?.tab == state.tab ? before?.element : nil
            // What lay beneath can be reached again only once it is drawn.
            DispatchQueue.main.async { UIAccessibility.post(notification: .screenChanged, argument: left) }
        }
        .animation(motion(still), value: json([card?.text("id") ?? "", site, prompts.shown("notice")?.number("id") ?? 0, plain]))
    }
}

/// What the page or Tarn has to say, with what can be done about it.
private struct Strip: View {
    let text: String
    let tint: Color
    let glyph: String
    let buttons: [JSON]
    let about: String
    let look: Look
    let tallest: CGFloat
    var dismiss: (() -> Void)?
    @State private var wait = Wait()

    var body: some View {
        let secure = look.secure
        Card(look: look, fill: secure.question, about: about, waits: buttons.map { $0.number("waits") }.max() ?? 0, wait: wait, tallest: tallest, inset: 12) {
            HStack(spacing: 12) {
                Badge(glyph: glyph, tint: tint, size: 40)
                Text(text).font(.subheadline).foregroundStyle(secure.text).frame(maxWidth: .infinity, alignment: .leading)
                if let dismiss {
                    Button(action: dismiss) { Icon("close", 18).foregroundStyle(secure.muted).frame(width: 44, height: 44) }.buttonStyle(Sinks(fades: false)).accessibilityLabel("Dismiss")
                }
            }
            if !buttons.isEmpty { Acts(buttons: buttons, wait: wait, secure: secure) }
        }
        .accessibilityAction(.escape) { dismiss?() }
        .onAppear { AccessibilityNotification.Announcement(text).post() }
    }
}

private struct Acts: View {
    let buttons: [JSON]
    let wait: Wait
    let secure: Guarded

    var body: some View {
        HStack(spacing: 10) {
            ForEach(buttons.map { json($0) }, id: \.self) { said in
                let button = object(said)
                Push(label: button.text("label"), secure: secure, main: button.on("main")) { Core.shared.call(button.part("call")) }
                    .waits(button.number("waits") > 0 && !wait.ready)
            }
        }
    }
}

private struct Notice: View {
    let notice: JSON
    let look: Look
    let tallest: CGFloat
    @State private var high: CGFloat = 0
    @State private var left: Duration?
    @GestureState private var touched = false

    var body: some View {
        let (text, tone) = (notice.text("text"), notice.text("tone"))
        let glyph = ["success": "circle-check", "warning": "triangle-alert"][tone] ?? "info"
        Strip(text: text, tint: look.secure.tint(tone == "warning" ? "warning" : "muted"), glyph: glyph, buttons: notice.list("actions"), about: json(notice), look: look, tallest: tallest, dismiss: dismiss)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { high = $0 }
            .background(alignment: .bottom) { waiting }
            .simultaneousGesture(DragGesture(minimumDistance: 0).updating($touched) { _, held, _ in held = true })
            .animation(motion(look.still), value: touched)
            .task(id: json([touched, notice["ms"] ?? NSNull()])) {
                guard !touched, let shown = notice["ms"] as? Int else { return }
                let (rest, since) = (left ?? .milliseconds(shown), ContinuousClock.now)
                try? await Task.sleep(for: rest)
                if Task.isCancelled { left = rest - (.now - since) } else { dismiss() }
            }
    }

    /// The downloads that wait their turn peek out above it, and stand clear of it under a finger.
    private var waiting: some View {
        let behind = notice["behind"] as? [String] ?? []
        let step: CGFloat = touched ? high + 8 : 9
        return ForEach((0 ..< min(2, behind.count)).reversed(), id: \.self) { at in
            let deep = CGFloat(at + 1)
            let scale: CGFloat = touched ? 1 : 1 - 0.05 * deep
            let opacity: Double = touched ? 1 : 1 - 0.18 * Double(at + 1)
            Text(behind[at]).font(.subheadline).foregroundStyle(look.secure.text).lineLimit(2)
                .padding(.horizontal, 20)
                .frame(maxWidth: .infinity, minHeight: high, maxHeight: high, alignment: .leading)
                .surface(look, look.secure.question, in: .rect(cornerRadius: fit(32)), solid: true)
                .scaleEffect(scale)
                .opacity(opacity)
                .offset(y: -deep * step)
        }
        .accessibilityHidden(true)
    }

    private func dismiss() { Core.shared.call(command("notice", ["act": "dismiss", "text": notice.text("text")])) }
}

/// A download that waits until the user keeps it.
private struct HeldCard: View {
    let held: JSON
    let look: Look
    let tallest: CGFloat
    @State private var wait = Wait()

    var body: some View {
        let secure = look.secure
        Card(look: look, fill: secure.warning, about: json(held), waits: held.list("buttons").map { $0.number("waits") }.max() ?? 0, wait: wait, tallest: tallest) {
            HStack(spacing: 14) {
                Badge(glyph: "triangle-alert", tint: secure.danger)
                Text(held.text("name")).font(.system(.title3, weight: .semibold)).foregroundStyle(secure.text)
            }
            Text(held.text("note")).font(.callout).foregroundStyle(secure.muted)
            Acts(buttons: held.list("buttons"), wait: wait, secure: secure)
        }
        .onAppear { AccessibilityNotification.Announcement(held.text("name") + "\n" + held.text("note")).post() }
    }
}
