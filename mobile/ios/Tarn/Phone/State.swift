// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

import SwiftUI

nonisolated extension Color {
    /// `#rgb`, `#rrggbb` or `#rrggbbaa`
    init(hex: String) {
        let digits = hex.dropFirst()
        let long = digits.count == 3 ? digits.map { "\($0)\($0)" }.joined() : String(digits)
        let rgba = UInt32(long.count == 6 ? long + "ff" : long, radix: 16) ?? 0
        let part = { (shift: UInt32) in Double(rgba >> shift & 0xff) / 255 }
        self.init(.sRGB, red: part(24), green: part(16), blue: part(8), opacity: part(0))
    }

    var solid: Color { Color(uiColor: UIColor(self).withAlphaComponent(1)) }
}

extension [String: Any] {
    func text(_ name: String) -> String { self[name] as? String ?? "" }
    func words(_ name: String) -> String? { self[name] as? String }
    func on(_ name: String) -> Bool { self[name] as? Bool ?? false }
    func number(_ name: String) -> Int { self[name] as? Int ?? 0 }
    func part(_ name: String) -> JSON { self[name] as? JSON ?? [:] }
    func shown(_ name: String) -> JSON? { self[name] as? JSON }
    func list(_ name: String) -> [JSON] { self[name] as? [JSON] ?? [] }
    func color(_ name: String) -> Color { Color(hex: text(name)) }
}

/// A part of the core's state as it came, for a view that draws what it finds there.
struct Part: Equatable {
    let at: JSON

    static func == (one: Part, other: Part) -> Bool { (one.at as NSDictionary).isEqual(to: other.at) }
}

/// The colours of what the core asks and warns of, which no theme reaches.
struct Guarded: Equatable {
    let question, warning, site, text, muted, control, hairline, accent, onAccent, link, alert, danger, success: Color

    /// The theme's own colours, for what is no question or warning.
    init(theme colors: JSON, _ secure: JSON) {
        (question, warning, site) = (colors.color("surface"), colors.color("surface"), colors.color("surface"))
        (text, muted, control, hairline) = (colors.color("text"), colors.color("muted"), colors.color("control"), colors.color("hairline"))
        (accent, onAccent, link) = (colors.color("accent"), colors.color("onAccent"), colors.color("accentText"))
        (alert, danger, success) = (secure.color("warning"), secure.color("danger"), secure.color("success"))
    }

    init(_ secure: JSON, _ panels: JSON) {
        (question, warning, site) = (panels.color("question"), panels.color("warning"), panels.color("site"))
        (text, muted, control, hairline) = (secure.color("text"), secure.color("muted"), secure.color("control"), secure.color("hairline"))
        (accent, onAccent, link) = (secure.color("accent"), secure.color("onAccent"), secure.color("accentText"))
        (alert, danger, success) = (secure.color("warning"), secure.color("danger"), secure.color("success"))
    }

    func tint(_ name: String) -> Color {
        switch name {
        case "warning": alert
        case "danger": danger
        case "success": success
        case "accent": link
        default: muted
        }
    }
}

enum Finish { static var round: CGFloat = 1 }

/// A corner of the design as round as the user wants it.
func fit(_ corner: CGFloat) -> CGFloat { Finish.round <= 1 ? corner * Finish.round : max(corner, min(corner * Finish.round, 32)) }

/// The colours the core resolved for the screen. Those of the address are its security colours.
struct Look: Equatable {
    let light, glass, clear, still, haptics: Bool
    /// How round corners are, against those of Tarn's own design.
    let round: CGFloat
    let font: Font.Design?
    let searchEffect: Moving?
    let bar, card, field, tile, text, muted, hairline, accent, page, group, chip, address, addressText, addressWarning, error: Color
    /// What lies raised on the glass, and on an opaque surface; the shield of a page that is protected.
    let lifted, raised, shield: Color
    let secure, own: Guarded
    /// The gradient beneath a window, and its angle as in CSS.
    let window: [Color]
    let slope: CGFloat
    /// The accent over that gradient, on the phone only.
    let wash: [Color]
    let washSlope: CGFloat

    init(_ theme: JSON) {
        let (colors, floating, secure) = (theme.part("colors"), theme.part("floating"), theme.part("secure"))
        (light, glass, clear, still, haptics) = (theme.on("light"), theme.on("glass"), theme.on("clearGlass"), theme.on("reduceMotion"), theme.on("haptics"))
        round = CGFloat(theme.part("radius")["share"] as? Double ?? 1)
        font = Self.design(theme.text("font"))
        window = [theme.part("backdrop").color("from"), theme.part("backdrop").color("to")]
        slope = CGFloat(theme.part("backdrop")["angle"] as? Double ?? 180)
        wash = (theme.part("wash")["colors"] as? [String] ?? []).map(Color.init(hex:))
        washSlope = CGFloat(theme.part("wash")["angle"] as? Double ?? 180)
        searchEffect = theme.shown("searchEffect").map(Moving.init)
        // The system's glass evens out the page by itself; the clear one does not.
        let onGlass = theme.part("onGlass")
        let system = if #available(iOS 26, *) { glass && !clear } else { false }
        let fills = system ? onGlass : floating
        (bar, card, field, tile) = (fills.color("bar"), fills.color("card"), fills.color("field"), fills.color("tile"))
        (text, muted) = (floating.color("text"), floating.color("muted"))
        (lifted, raised, shield) = (floating.color("lifted"), floating.color("raised"), secure.color("shield"))
        (hairline, accent, page, group) = (colors.color("hairline"), colors.color("accentText"), colors.color("page"), colors.color("group"))
        (chip, address) = (theme.part("panels").color("addressSolid"), (system ? onGlass : theme.part("panels")).color("address"))
        (self.secure, own) = (Guarded(secure, theme.part("panels")), Guarded(theme: colors, secure))
        (addressText, addressWarning, error) = (secure.color("text"), secure.color("notSecure"), secure.color("danger"))
    }

    /// The system's own faces stand in for the fonts a theme may name.
    private static func design(_ font: String) -> Font.Design? {
        let has = { (names: [String]) in names.contains { font.localizedCaseInsensitiveContains($0) } }
        return has(["mono", "menlo", "courier"]) ? .monospaced : has(["rounded"]) ? .rounded : has(["new york", "georgia", "serif", "times"]) && !has(["sans"]) ? .serif : nil
    }
}

/// What moves, on its ground.
struct Moving: Equatable {
    let ground: Color
    let every: Int
    let moves, touches: Bool
    let strength: Double

    init(_ of: JSON) {
        (ground, every, moves, touches) = (of.words("color").map(Color.init(hex:)) ?? of.color("ground"), of.number("every"), of["moves"] as? Bool ?? true, of.on("touches"))
        strength = of["strength"] as? Double ?? 1
    }
}

/// What the address says of the open page. `glass` lets it lie on glass; `warned` marks a page that is not secure.
struct Address: Equatable {
    let host, spoken: String
    let warned, secure, glass: Bool
}

/// A page of a split and its `place` in the room, as shares; `note` says why it shows no page.
struct Pane: Equatable, Identifiable {
    let id: String
    let front: Bool
    let place: [CGFloat]
    let address: Address
    let note: String?
    let acts: Part

    init(_ pane: JSON) {
        (id, front, note) = (pane.text("tab"), pane.on("front"), pane.words("note"))
        place = (pane["place"] as? [Double] ?? [0, 0, 1, 1]).map { CGFloat($0) }
        acts = Part(at: ["acts": pane.list("acts")])
        address = Address(host: pane.text("host"), spoken: pane.text("label"), warned: pane["warning"] is String, secure: pane.on("secure"), glass: false)
    }
}

/// `call` opens it; `held` is what the core names its menu by.
struct Site: Equatable, Identifiable {
    let id: Int
    let title, detail: String
    let icon: String?
    let glyph: String
    let call: String
    var held: String?

    init(_ id: Int, tile: JSON) {
        self.id = id
        held = ["link", "tab"].lazy.compactMap { name in tile[name].flatMap { $0 is NSNull ? nil : json([name: $0]) } }.first
        (title, detail, icon, glyph) = (tile.text("label"), tile.text("host"), tile["icon"] as? String, "globe")
        call = json(tile.part("call"))
    }

    init(_ id: Int, row: JSON) {
        self.id = id
        (title, detail, icon, glyph) = (row.text("label"), row.text("detail"), row["icon"] as? String, row.text("glyph"))
        call = json(command("pick", ["id": row.text("id")]))
    }

    init(_ id: Int, go: JSON) {
        self.id = id
        (title, detail, icon, glyph) = (go.text("label"), go.text("does"), nil, go.text("glyph"))
        call = json(command("go"))
    }

    func open() { send(call) }
}

func object(_ json: String) -> JSON { (try? JSONSerialization.jsonObject(with: Data(json.utf8))) as? JSON ?? [:] }

func send(_ call: String) { Core.shared.call(object(call)) }

/// Why the page does not show, and what to do about it.
struct Trouble: Equatable {
    let text, acts: String

    var buttons: [JSON] { object(acts).list("buttons") }

    init?(_ page: JSON) {
        guard let shown = page["error"] as? JSON ?? page["hung"] as? JSON else { return nil }
        (text, acts) = (shown.text("text"), json(shown))
    }
}

struct Mark: Equatable {
    let glyph, note: String

    init?(_ mark: Any?) {
        guard let mark = mark as? JSON else { return nil }
        (glyph, note) = (mark.text("glyph"), mark.text("note"))
    }
}

struct Start: Equatable {
    let tiles: [Site]
    let note: Mark?
    let ink: Color
    let lake, editable: Bool
    /// What runs on this device's ports, while Web Inspector is on.
    let servers: Part?
}

/// The open field. Of `text`, what follows `typed` is the core's completion.
struct Entry: Equatable {
    let new, editable: Bool
    let text, typed, hint: String
    let tiles, rows: [Site]
    let rejected: Int
    let rejection: String

    init?(_ field: JSON) {
        guard field.on("open") else { return nil }
        (new, editable, text, hint) = (field.on("new"), field.on("canEditUrl"), field.text("text"), field.text("hint"))
        typed = String(decoding: text.utf16.prefix((field["select"] as? [Int])?.first ?? 0), as: UTF16.self)
        tiles = field.list("tiles").enumerated().map { Site($0, tile: $1) }
        let found = (field.list("answers") + field.list("rows")).enumerated().map { Site($0, row: $1) }
        rows = found + ((field["go"] as? JSON).map { [Site(found.count, go: $0)] } ?? [])
        (rejected, rejection) = (field.number("rejected"), field.text("rejectedNote"))
    }
}

/// The parts of the core's state that the screen shows.
struct PhoneState: Equatable {
    let look: Look
    let address: Address?
    /// `cover` hides Tarn in the app switcher.
    let mode, cover: Mark?
    let ground: Color?
    let tab, picture: String?
    /// How the lock and the button of the tabs are read.
    let shield, tabs: String
    let loading, folded, leftHanded, burner, shares, back, forward: Bool
    /// Whether the bar takes swipes.
    let swipes: Bool
    let panes: [Pane]
    let dividers: Part
    let start: Start?
    let lake: Bool
    let backdrop: Moving
    let document, setup: Part?
    let bare: Bool
    let field: Entry?
    let trouble: Trouble?
    let tip: Part?
    let media, calendar, page, prompts, deck, spaces, settings: Part
    let turned: Part?
    let panel: Part?
    let tablet: Tablet?

    init(_ parts: JSON) {
        let (bar, page, tabs, start) = (parts.part("bar"), parts.part("page"), parts.part("tabs"), parts.part("start"))
        let split = parts.part("tablet").shown("split") ?? page.part("split")
        tablet = Tablet(parts)
        look = Look(parts.part("theme"))
        address = page.on("empty") ? nil
            : Address(host: bar.text("shortHost"), spoken: bar.text("label"), warned: bar["warning"] is String, secure: page.on("secure"), glass: bar.on("glass"))
        (mode, cover) = (Mark(page["mode"]), Mark(page["cover"]))
        panes = split.list("panes").map(Pane.init)
        dividers = Part(at: ["lines": split.list("dividers")])
        (back, forward, swipes) = (bar.on("back"), bar.on("forward"), bar.on("swipes"))
        ground = (page["tone"] as? String).map(Color.init(hex:))
        let active = tabs["active"] as? String
        tab = active
        picture = (tabs.list("tabs") + tabs.list("tiles")).first { $0.text("id") == active }?["still"] as? String
        (shield, self.tabs) = (bar.part("shield").text("label"), bar.text("tabsLabel"))
        (loading, folded, leftHanded, burner, shares) = (bar.on("loading"), bar.on("folded"), bar.on("leftHanded"), bar.on("burner"), bar.on("share"))
        tip = bar.shown("tip").map(Part.init)
        (media, calendar, settings) = (Part(at: parts.part("media")), Part(at: parts.part("calendar")), Part(at: parts.part("settings")))
        turned = parts.shown("settingsPage").map(Part.init)
        self.start = start.on("shown")
            ? Start(tiles: start.list("tiles").enumerated().map { Site($0, tile: $1) }, note: Mark(start["note"]), ink: start.color("ink"),
                    lake: start.on("lake"), editable: start.on("canEditLinks"), servers: start.shown("servers").map(Part.init))
            : nil
        lake = start.on("lake")
        backdrop = Moving(start.part("backdrop"))
        (document, setup) = (parts.shown("json").flatMap { $0.isEmpty ? nil : Part(at: $0) }, parts.shown("setup").flatMap { $0.isEmpty ? nil : Part(at: $0) })
        bare = bar["plus"] as? Bool == false
        field = Entry(parts.part("suggestions"))
        trouble = Trouble(page)
        (self.page, prompts, deck, spaces) = (Part(at: page), Part(at: parts.part("prompts")), Part(at: tabs), Part(at: parts.part("spaces")))
        panel = parts.part("panel").isEmpty ? nil : Part(at: parts.part("panel"))
    }
}
