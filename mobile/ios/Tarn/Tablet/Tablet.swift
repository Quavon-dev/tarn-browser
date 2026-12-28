// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

/// A tab as the sidebar and the strip across the top name it.
struct TabRow: Equatable {
    let site: Site
    let spoken, closes: String
    let loading, unread, asleep, muted, playing: Bool

    init(_ tab: JSON, playing: String?) {
        let id = tab.text("id")
        site = Site(0, tile: ["label": tab.text("title"), "host": tab.text("host"), "icon": tab["icon"] ?? NSNull(), "tab": id, "call": command("activate", ["tab": id])])
        (spoken, closes) = (tab.text("spoken"), tab.text("closes"))
        (loading, unread, asleep, muted) = (tab.on("loading"), tab.on("unread"), tab.on("asleep"), tab.on("muted"))
        self.playing = id == playing
    }
}

/// A row of the command card: `does` names what choosing it does, `more` whether the core offers more for it by its `id`.
struct Found: Equatable, Identifiable {
    let id, does: String
    let site: Site
    let more: Bool

    init(_ row: JSON, does: String = "", more: Bool = false) {
        (id, self.does, self.more) = (row.text("id"), row.words("does") ?? does, more || row.on("more"))
        site = Site(0, row: row)
    }

    init(go: JSON) {
        (id, does, more) = ("go", go.text("does"), false)
        site = Site(0, go: go)
    }
}

struct Finds: Equatable {
    let title: String?
    let rows: [Found]

    /// What Enter does first, then the core's sections, then the pages visited before.
    static func all(_ field: JSON) -> [Finds] {
        guard field.on("open") else { return [] }
        let first = field.shown("go").map { [Found(go: $0)] } ?? []
        let before = field.on("blank") ? [] : field.list("rows").map { Found($0, does: "Open", more: true) }
        let sections = field.list("sections").map { Finds(title: $0.text("title"), rows: $0.list("rows").map { Found($0) }) }
        return ([Finds(title: nil, rows: first + field.list("answers").map { Found($0, does: "Copy") })] + sections + [Finds(title: "History", rows: before)]).filter { !$0.rows.isEmpty }
    }
}

/// How the user wants the sidebar and what lies around the page to look.
struct Style: Equatable {
    let tiles: String
    let cards, dots, dim, autoHide, slim, compact: Bool
    /// The room around the page, between the panes of a split, and how round both are.
    let page, panes, corner: CGFloat

    init(_ style: JSON, compact: Bool) {
        let frame = style.shown("frame")
        (tiles, cards, dots, dim) = (style.text("tiles"), style.on("cards"), style.on("dots"), style.on("dim"))
        (autoHide, slim, self.compact) = (style.on("autoHide"), style.on("slim"), compact)
        let side = { (name: String, own: CGFloat) in (frame?[name] as? Double).map { CGFloat($0) } ?? own }
        (page, panes, corner) = (side("page", 0), side("panes", 5), side("corner", 14))
    }

    /// The height of a sidebar's row and of what is raised in it.
    var step: CGFloat { compact ? 40 : 44 }
    var pill: CGFloat { compact ? 36 : 40 }
    var tile: CGFloat { tiles == "compact" ? 36 : 40 }
    var across: Int { tiles == "wide" ? 3 : tiles == "compact" ? 5 : 4 }
}

/// What a window with room for the sidebar shows beside the phone's state.
struct Tablet: Equatable {
    /// The sidebar is docked, or lies over the page as long as the pointer is at the edge. `over`: the address lies above the page.
    let sidebar, over, peeking: Bool
    let hint, host: String
    let shield: Part
    let strip, switcher, card: Part?
    let side: Part
    let style: Style
    let tabs: [String: TabRow]
    let tints: [Int: Color]
    let spoken: [String: String]
    let found: [Finds]

    init?(_ parts: JSON) {
        let tablet = parts.part("tablet")
        guard tablet.on("shown") else { return nil }
        let (bar, deck, side) = (parts.part("bar"), parts.part("tabs"), parts.part("sidebar"))
        (sidebar, over, peeking) = (tablet.on("sidebar"), tablet.text("address") == "top", tablet.on("peeking"))
        (hint, host, shield) = (tablet.text("hint"), bar.text("host"), Part(at: bar.part("shield")))
        (strip, switcher, card) = (tablet.shown("strip").map(Part.init), tablet.shown("switcher").map(Part.init), tablet.shown("card").map(Part.init))
        self.side = Part(at: side)
        style = Style(tablet.part("style"), compact: parts.part("theme").on("compact"))
        tabs = Dictionary((deck.list("tabs") + deck.list("tiles")).map { ($0.text("id"), TabRow($0, playing: side.words("playing"))) }) { $1 }
        tints = Dictionary(deck.list("groups").compactMap { group in group.words("tint").map { (group.number("id"), Color(hex: $0)) } }) { $1 }
        spoken = Dictionary(["folder", "group"].flatMap { kind in deck.list(kind + "s").map { (kind + String($0.number("id")), $0.text("spoken")) } }) { $1 }
        found = Finds.all(parts.part("suggestions"))
    }
}

/// Where the tablet's controls lie, in points.
enum Side {
    static let edge: CGFloat = 7
    static let gap: CGFloat = 7
    static let corner: CGFloat = 22
    static let tab: CGFloat = 14
    static let touch: CGFloat = 44
    static let field: CGFloat = 40
}
