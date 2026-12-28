// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import dev.tarn.android.phone.Held
import dev.tarn.android.phone.PhoneState
import dev.tarn.android.phone.Ring
import dev.tarn.android.phone.Site
import dev.tarn.android.phone.color
import dev.tarn.android.phone.command
import dev.tarn.android.phone.objects
import dev.tarn.android.phone.phone
import dev.tarn.android.phone.ring
import dev.tarn.android.phone.words
import dev.tarn.android.shell.FRAME
import dev.tarn.android.shell.Frame
import org.json.JSONArray
import org.json.JSONObject

/** Where the chrome lies: the [sidebar] beside the page, and [over] the page the address, unless the sidebar holds it. */
@Immutable
internal data class Layout(val sidebar: Boolean, val over: Boolean, val hint: String)

/** The tabs in a row across the top: the kept ones as icons, then the others, a split's together. */
@Immutable
internal data class Strip(val pinned: List<String>, val tabs: List<List<String>>)

/** A page of a split. [place]: left, top, width and height as shares of the pages' room. [note]: why it shows no page. */
@Immutable
internal data class Pane(val tab: String, val front: Boolean, val place: List<Float>, val host: String, val label: String, val warning: String?, val note: String?, val secure: Boolean)

/** The line between panes, [column]: one beside the other. */
@Immutable
internal data class Border(val column: Boolean, val line: List<Float>)

@Immutable
internal data class Split(val panes: List<Pane>, val borders: List<Border>) {
    val front get() = panes.firstOrNull { it.front }
}

/** The recent tabs shown while Ctrl is held. */
@Immutable
internal data class Recent(val tabs: List<String>, val at: Int, val hint: String)

@Immutable
internal data class Tab(val site: Site, val loading: Boolean, val unread: Boolean, val asleep: Boolean, val muted: Boolean, val playing: Boolean, val spoken: String)

/** What a closed folder or group holds: the icons of its first [sites] and how many tabs. */
@Immutable
internal data class Holds(val sites: List<String>, val count: Int)

/** A line of the sidebar: one tab, the tabs of a split, or a folder. */
@Immutable
internal sealed interface Line {
    val depth: Int

    data class Tabs(val ids: List<String>, override val depth: Int) : Line
    data class Folder(val id: Long, val name: String, val icon: String, val open: Boolean, val holds: Holds?, override val depth: Int, val spoken: String = name) : Line
}

@Immutable
internal data class Group(val id: Long, val name: String, val icon: String, val tint: Color?, val open: Boolean, val holds: Holds?, val lines: List<Line>, val spoken: String = name)

/** A chat, a bookmark or the way to those left out. [mark]: the bookmark's number. [open]: whether a bookmark folder is. */
@Immutable
internal data class Item(val id: String, val site: Site, val mark: Long?, val depth: Int, val open: Boolean?)

/** The chats or the bookmarks, folded beneath their [title]. [on]: what the core calls the list. */
@Immutable
internal data class Listed(val on: String, val title: String, val open: Boolean, val fold: JSONObject, val items: List<Item>, val more: Act, val glyph: String)

/** How the user wants the sidebar and what lies around the page to look. [frame]: the one they picked, if any. */
@Immutable
internal data class Style(val tiles: String, val cards: Boolean, val dots: Boolean, val dim: Boolean, val autoHide: Boolean, val slim: Boolean, val compact: Boolean, val frame: Frame)

/** What the pointer rests on: a tab's picture and what it says of itself. */
@Immutable
internal data class Card(val tab: String, val title: String, val detail: String, val note: String?, val still: String?)

@Immutable
internal data class Act(val label: String, val call: JSONObject)

/** [fresh]: the tab in front is a new one, which the row "New Tab" stands for. [pins]: tabs can become tiles or be pinned. */
@Immutable
internal data class Side(
    val title: String?,
    val fresh: Boolean,
    val pins: Boolean,
    val tiles: List<String>,
    val pinned: List<Line>,
    val top: Group?,
    val groups: List<Group>,
    val loose: List<Line>,
    val lists: List<Listed>,
    val ring: Ring?,
    val acts: List<Act>,
    val dots: List<Long>,
    val dot: Int?,
)

@Immutable
internal data class Space(val held: Held, val call: JSONObject?, val opens: String?, val within: List<Space> = emptyList())

@Immutable
internal data class Shield(val glyph: String, val label: String, val ink: Color)

/** A row of the command card: [does] names what choosing it does; there is [more] the core offers for it by its [id]. */
@Immutable
internal data class Found(val site: Site, val does: String, val id: String? = null, val more: Boolean = false)

@Immutable
internal data class Section(val title: String?, val rows: List<Found>)

@Immutable
internal data class TabletState(
    val phone: PhoneState,
    val layout: Layout,
    val side: Side,
    val tabs: Map<String, Tab>,
    val host: String,
    val shield: Shield,
    val back: Boolean,
    val forward: Boolean,
    val found: List<Section>,
    val spaces: List<Space>,
    val selected: Color,
    val strip: Strip?,
    val split: Split?,
    val recent: Recent?,
    val style: Style,
    val peeking: Boolean,
    val card: Card?,
)

private fun JSONArray.strings() = List(length(), ::getString)

private fun holds(of: JSONObject) = of.optJSONObject("holds")?.let { Holds(it.getJSONArray("sites").strings(), it.getInt("count")) }

private fun item(row: JSONObject): Item {
    val site = Site(row.getString("title"), row.getString("detail"), row.words("icon"), row.getString("glyph"), row.getJSONObject("call"))
    return Item(row.getString("id"), site, if (row.has("mark")) row.getLong("mark") else null, row.getInt("depth"), if (row.isNull("open")) null else row.getBoolean("open"))
}

private fun listed(list: JSONObject): Listed {
    val (fold, more) = list.getJSONObject("fold") to list.getJSONObject("more")
    return Listed(
        fold.getString("on"),
        list.getString("title"),
        list.getBoolean("open"),
        fold,
        list.getJSONArray("rows").objects().map(::item),
        Act(more.getString("label"), more.getJSONObject("call")),
        more.getString("glyph"),
    )
}

/** What a screen reader says of the folders and groups, by their id. */
internal class Spoken(val folders: Map<Long, String> = emptyMap(), val groups: Map<Long, String> = emptyMap())

internal fun line(row: JSONObject, within: Int = 0, spoken: Spoken = Spoken()): Line {
    val depth = row.getInt("depth") + within
    return if (row.getString("kind") == "folder") row.getLong("id").let { Line.Folder(it, row.getString("name"), row.getString("icon"), row.getBoolean("open"), holds(row), depth, spoken.folders[it] ?: row.getString("name")) }
    else Line.Tabs(row.getJSONArray("tabs").strings(), depth)
}

private fun group(group: JSONObject, tints: Map<Long, Color>, spoken: Spoken) =
    Group(group.getLong("id"), group.getString("name"), group.getString("icon"), tints[group.getLong("id")], group.getBoolean("open"), holds(group), group.getJSONArray("rows").objects().map { line(it, 1, spoken) }, spoken.groups[group.getLong("id")] ?: group.getString("name"))

internal fun side(side: JSONObject, tints: Map<Long, Color> = emptyMap(), spoken: Spoken = Spoken()): Side {
    val dots = side.getJSONObject("dots")
    return Side(
        side.words("title"),
        side.getBoolean("fresh"),
        side.getBoolean("pins"),
        side.getJSONArray("tiles").strings(),
        side.getJSONArray("pinned").objects().map { line(it, spoken = spoken) },
        side.optJSONObject("top")?.let { group(it, tints, spoken) },
        side.getJSONArray("groups").objects().map { group(it, tints, spoken) },
        side.getJSONArray("loose").objects().map { line(it, spoken = spoken) },
        side.getJSONArray("lists").objects().map(::listed),
        ring(side),
        side.getJSONArray("acts").objects().map { Act(it.getString("label"), it.getJSONObject("call")) },
        dots.getJSONArray("spaces").run { List(length(), ::getLong) },
        if (dots.isNull("current")) null else dots.getInt("current"),
    )
}

private fun tab(tab: JSONObject, playing: String?, dots: Boolean) = tab.getString("id").let { id ->
    val site = Site(tab.getString("title"), tab.getString("host"), tab.words("icon"), null, command("activate", "tab" to id), tab = id)
    id to Tab(site, tab.getBoolean("loading"), dots && tab.getBoolean("unread"), tab.getBoolean("asleep"), tab.getBoolean("muted"), id == playing, tab.getString("spoken"))
}

/** What the card lists: what Enter does first, then the core's sections, then the pages visited before. */
internal fun found(field: JSONObject): List<Section> {
    if (!field.getBoolean("open")) return emptyList()
    fun rows(name: String, does: String) = field.getJSONArray(name).objects().map { row ->
        Found(Site(row.getString("label"), row.getString("detail"), row.words("icon"), row.getString("glyph"), command("pick", "id" to row.getString("id"))), row.words("does") ?: does, row.getString("id"), name == "rows")
    }
    val go = field.optJSONObject("go")?.let { Found(Site(it.getString("label"), "", null, it.getString("glyph"), command("go")), it.getString("does")) }
    val sections = field.getJSONArray("sections").objects().map { section ->
        Section(
            section.getString("title"),
            section.getJSONArray("rows").objects().map { row ->
                val site = Site(row.getString("label"), row.getString("detail"), row.words("icon"), row.getString("glyph"), command("pick", "id" to row.getString("id")))
                Found(site, row.words("does").orEmpty(), row.getString("id"), row.getBoolean("more"))
            },
        )
    }
    val before = if (field.getBoolean("blank")) emptyList() else rows("rows", "Open")
    return (listOf(Section(null, listOfNotNull(go) + rows("answers", "Copy"))) + sections + Section("History", before)).filter { it.rows.isNotEmpty() }
}

private fun spaces(spaces: JSONObject): List<Space> {
    val list = spaces.getJSONArray("spaces").objects().filter { !it.getBoolean("hidden") || it.getBoolean("shown") }.map { space ->
        val ix = space.getInt("ix")
        Space(Held(space.getString("label"), true, "$ix", space.getBoolean("shown")), command("space", "ix" to ix), null)
    }
    val more = listOf("leave", "private").mapNotNull { name -> spaces.optJSONObject(name)?.let { Space(Held(it.getString("label"), true, name, false), it.getJSONObject("call"), null) } }
    val new = spaces.optJSONObject("new")?.let { Space(Held(it.getString("label"), true, "new", false), null, it.getString("opens")) }
    val menu = spaces.getJSONObject("menu")
    fun leaves(acts: JSONArray, name: String) = acts.objects().mapIndexed { at, act ->
        Space(Held(act.getString("label"), true, "$name$at", act.optBoolean("checked")), act.optJSONObject("call"), act.words("opens"))
    }
    val profiles = menu.getJSONObject("profiles")
    val within = leaves(profiles.getJSONArray("items"), "profile")
    val group = Space(Held(profiles.getString("label"), true, "profiles", items = within.map { it.held }), null, null, within)
    return list + more + listOfNotNull(new) + leaves(menu.getJSONArray("acts"), "act") + group
}

/** Left, top, width and height of a place as shares of the pages' room. */
internal fun shares(shares: JSONArray) = List(4) { shares.getDouble(it).toFloat() }

internal fun split(split: JSONObject): Split {
    return Split(
        split.getJSONArray("panes").objects().map {
            Pane(it.getString("tab"), it.getBoolean("front"), shares(it.getJSONArray("place")), it.getString("host"), it.getString("label"), it.words("warning"), it.words("note"), it.getBoolean("secure"))
        },
        split.getJSONArray("dividers").objects().map { Border(it.getString("divider") == "column", shares(it.getJSONArray("line"))) },
    )
}

private fun style(style: JSONObject, compact: Boolean): Style {
    val frame = style.optJSONObject("frame")?.let { Frame(it.getDouble("page").toFloat(), it.getDouble("panes").toFloat(), it.getDouble("corner").toFloat()) }
    return Style(style.getString("tiles"), style.getBoolean("cards"), style.getBoolean("dots"), style.getBoolean("dim"), style.getBoolean("autoHide"), style.getBoolean("slim"), compact, frame ?: FRAME)
}

private fun said(tabs: JSONObject, name: String) = tabs.getJSONArray(name).objects().associate { it.getLong("id") to it.getString("spoken") }

/** The parts of the core's state that the tablet's screen shows. */
internal fun tablet(part: (String) -> JSONObject): TabletState {
    val (bar, tabs, layout) = listOf(part("bar"), part("tabs"), part("tablet"))
    val shield = bar.getJSONObject("shield")
    val (sidebar, style) = part("sidebar") to style(layout.getJSONObject("style"), part("theme").getBoolean("compact"))
    val secure = part("theme").getJSONObject("secure")
    val phone = phone(part)
    val tint = shield.getString("tint").takeIf { it == "shield" } ?: "text"
    return TabletState(
        phone,
        Layout(layout.getBoolean("sidebar"), layout.getString("address") == "top", layout.getString("hint")),
        side(sidebar, tabs.getJSONArray("groups").objects().associate { it.getLong("id") to it.color("tint") }, Spoken(said(tabs, "folders"), said(tabs, "groups"))),
        (tabs.getJSONArray("tabs").objects() + tabs.getJSONArray("tiles").objects()).associate { tab(it, sidebar.words("playing"), style.dots) },
        bar.getString("host"),
        Shield(shield.getString("glyph"), shield.getString("label"), secure.color(tint)),
        bar.getBoolean("back"),
        bar.getBoolean("forward"),
        found(part("suggestions")),
        spaces(part("spaces")),
        phone.look.let { if (it.bar.alpha < 1f) it.field else it.raised },
        layout.optJSONObject("strip")?.let { strip -> Strip(strip.getJSONArray("pinned").strings(), strip.getJSONArray("tabs").run { List(length()) { getJSONArray(it).strings() } }) },
        layout.optJSONObject("split")?.let(::split),
        layout.optJSONObject("switcher")?.let { Recent(it.getJSONArray("tabs").strings(), it.getInt("at"), it.getString("hint")) },
        style,
        layout.getBoolean("peeking"),
        layout.optJSONObject("card")?.let { Card(it.getString("tab"), it.getString("title"), it.getString("detail"), it.words("note"), it.words("still")) },
    )
}
