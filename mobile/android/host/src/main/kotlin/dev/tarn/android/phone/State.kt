// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import android.os.Build
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import dev.tarn.android.tablet.Split
import dev.tarn.android.tablet.split
import org.json.JSONArray
import org.json.JSONObject

internal fun command(name: String, vararg fields: Pair<String, Any?>) =
    JSONObject().put("do", name).apply { fields.forEach { (key, value) -> put(key, value ?: JSONObject.NULL) } }

/** The colours the core resolved for the screen. Those of the address are its security colours; [tile] stands apart on a card, for [text] alone; [slope] is the angle of [window], the gradient beneath a new tab, as in CSS, and [wash] what a phone lays over it. */
@Immutable
internal data class Look(
    val light: Boolean,
    val bar: Color,
    val card: Color,
    val field: Color,
    val tile: Color,
    val text: Color,
    val muted: Color,
    val hairline: Color,
    val pressed: Color,
    val accent: Color,
    val page: Color,
    val address: Color,
    val addressText: Color,
    val addressSolid: Color,
    val notSecure: Color,
    val edge: Color,
    val raised: Color,
    val lifted: Color,
    val error: Color,
    val still: Boolean,
    val seeThrough: Boolean,
    val window: List<Color>,
    val slope: Float,
    val wash: Wash?,
)

@Immutable
internal data class Wash(val slope: Float, val colors: List<Color>)

/** What the address says of the open page, in the core's words. [glass] lets it lie on glass, with a mark for the words. */
@Immutable
internal data class Address(val host: String, val spoken: String, val warning: String?, val secure: Boolean, val glass: Boolean, val shield: String)

/** [command] opens it; [link] is its place among the quick links and [tab] its tab where it is one. */
@Immutable
internal data class Site(val title: String, val detail: String, val icon: String?, val glyph: String?, val command: JSONObject, val link: Int? = null, val tab: String? = null)

@Immutable
internal data class Mark(val name: String, val glyph: String, val note: String)

@Immutable
internal data class Scene(val ground: Color, val lake: Boolean, val moves: Boolean, val touches: Boolean, val every: Long, val strength: Float)

@Immutable
internal data class Start(val tiles: List<Site>, val editable: Boolean, val mark: Mark?, val ink: Color, val servers: Servers? = null)

/** The servers running on this device, and looking for them again. */
@Immutable
internal data class Servers(val title: String, val acts: List<Act>)

/** The open field. Of [text], what follows [typed] is the core's completion. */
@Immutable
internal data class Sheet(
    val new: Boolean,
    val text: String,
    val typed: String,
    val hint: String,
    val editable: Boolean,
    val tiles: List<Site>,
    val rows: List<Site>,
    val rejected: Int,
    val rejection: String,
)

@Immutable
internal data class Held(
    val label: String,
    val enabled: Boolean,
    val id: String,
    val checked: Boolean = false,
    val glyph: String? = null,
    val items: List<Held> = emptyList(),
    val ring: (() -> Ring?)? = null,
)

/** What to do while the page waits for a tap on one of its elements, and what [stops] that. */
@Immutable
internal data class Picking(val text: String, val stop: String, val stops: JSONObject)

/** The device's screen the page is shown at, in dp. */
@Immutable
internal data class Sized(val name: String, val width: Int, val height: Int)

/** A button of the core's: [call] is what pressing it does. */
@Immutable
internal data class Does(val label: String, val glyph: String?, val call: JSONObject)

/** What plays in a tab off screen; [site] opens that tab, [label] says so. */
@Immutable
internal data class Playing(val site: Site, val label: String, val private: Boolean, val acts: List<Does>)

@Immutable
internal data class Event(val title: String, val time: String, val now: Boolean, val join: Does?)

/** Today's events, or [note] why there are none, or what [ask]s for them. */
@Immutable
internal data class Day(val title: String, val note: String?, val ask: Does?, val events: List<Event>)

@Immutable
internal data class PhoneState(
    val look: Look,
    val address: Address?,
    val ground: Color?,
    val mode: Mark?,
    val tab: String?,
    val loading: Boolean,
    val tabs: String,
    val picture: String?,
    val folded: Boolean,
    val atEnd: Boolean,
    val leftHanded: Boolean,
    val plus: Boolean,
    val scene: Scene,
    val start: Start?,
    val sheet: Sheet?,
    val picking: Picking? = null,
    val size: Sized? = null,
    val playing: Playing? = null,
    val day: Day? = null,
    val tip: Does? = null,
    val swipes: Boolean = false,
    val beside: Beside = Beside(),
    val back: Boolean = false,
    val forward: Boolean = false,
    val burner: Boolean = false,
    val shares: Boolean = false,
    val split: Split? = null,
    val document: Document? = null,
)

internal fun JSONObject.words(name: String): String? = if (isNull(name)) null else getString(name)

internal fun JSONObject.color(name: String) = rgba(getString(name))

internal fun JSONArray?.objects(): List<JSONObject> = if (this == null) emptyList() else List(length(), ::getJSONObject)

/** `#rrggbbaa` */
internal fun rgba(hex: String): Color {
    val rgba = hex.drop(1).toLong(16)
    return Color((rgba shr 8 or (rgba and 0xff shl 24)).toInt())
}

internal fun look(theme: JSONObject): Look {
    val (colors, floating, secure) = listOf("colors", "floating", "secure").map(theme::getJSONObject)
    val glass = theme.getBoolean("glass") && Build.VERSION.SDK_INT >= 31
    fun fill(name: String) = floating.color(name).let { if (glass) it else it.copy(alpha = 1f) }
    return Look(
        light = theme.getBoolean("light"),
        bar = fill("bar"),
        card = fill("card"),
        field = if (glass) floating.color("field") else colors.color("control"),
        tile = if (theme.getBoolean("light")) Color.Black.copy(alpha = 0.06f) else if (glass) floating.color("tile") else colors.color("control"),
        text = floating.color("text"),
        muted = floating.color("muted"),
        hairline = colors.color("hairline"),
        pressed = colors.color("pressed"),
        accent = colors.color("accentText"),
        page = colors.color("page"),
        address = theme.getJSONObject("panels").color("address"),
        addressText = secure.color("text"),
        addressSolid = theme.getJSONObject("panels").color("addressSolid"),
        notSecure = secure.color("notSecure"),
        edge = secure.color("hairline"),
        raised = floating.color("raised"),
        lifted = floating.color("lifted"),
        error = secure.color("danger"),
        still = theme.getBoolean("reduceMotion"),
        seeThrough = theme.getBoolean("seeThrough"),
        window = theme.getJSONObject("backdrop").let { listOf(it.color("from"), it.color("to")) },
        slope = theme.getJSONObject("backdrop").getDouble("angle").toFloat(),
        wash = theme.optJSONObject("wash")?.let { Wash(it.getDouble("angle").toFloat(), it.getJSONArray("colors").run { List(length()) { ix -> rgba(getString(ix)) } }) },
    )
}

private fun mark(of: JSONObject, name: String) = of.optJSONObject(name)?.let { Mark(it.getString("name"), it.getString("glyph"), it.getString("note")) }

private fun tile(tile: JSONObject) =
    Site(
        tile.getString("label"),
        tile.getString("host"),
        tile.words("icon"),
        null,
        tile.getJSONObject("call"),
        if (tile.has("link")) tile.getInt("link") else null,
        tile.words("tab"),
    )

private fun row(row: JSONObject) = Site(row.getString("label"), row.getString("detail"), row.words("icon"), row.getString("glyph"), command("pick", "id" to row.getString("id")))

private fun start(start: JSONObject): Start? {
    if (!start.getBoolean("shown")) return null
    return Start(
        start.getJSONArray("tiles").objects().map(::tile),
        start.getBoolean("canEditLinks"),
        mark(start, "note"),
        start.color("ink"),
        start.optJSONObject("servers")?.let { Servers(it.getString("title"), it.getJSONArray("acts").objects().map(::act)) },
    )
}

private fun scene(start: JSONObject): Scene {
    val backdrop = start.getJSONObject("backdrop")
    return Scene(
        backdrop.color("ground"),
        start.getBoolean("lake"),
        backdrop.getBoolean("moves"),
        backdrop.getBoolean("touches"),
        backdrop.getLong("every"),
        backdrop.getDouble("strength").toFloat(),
    )
}

private fun sheet(field: JSONObject): Sheet? {
    if (!field.getBoolean("open")) return null
    val text = field.getString("text")
    val go = field.optJSONObject("go")?.let { Site(it.getString("label"), it.getString("does"), null, it.getString("glyph"), command("go")) }
    val found = listOf("answers", "rows").flatMap { field.getJSONArray(it).objects().map(::row) } + listOfNotNull(go)
    return Sheet(
        field.getBoolean("new"),
        text,
        text.take(field.getJSONArray("select").getInt(0)),
        field.getString("hint"),
        field.getBoolean("canEditUrl"),
        field.optJSONArray("tiles").objects().map(::tile),
        found,
        field.getInt("rejected"),
        field.getString("rejectedNote"),
    )
}

private fun does(act: JSONObject) = Does(act.getString("label"), act.words("glyph"), act.getJSONObject("call"))

private fun playing(media: JSONObject): Playing? {
    if (!media.optBoolean("shown")) return null
    val site = Site(media.getString("title"), "", media.words("icon"), "music", media.getJSONObject("call"))
    return Playing(site, media.getString("label"), media.getBoolean("private"), media.getJSONArray("acts").objects().map(::does))
}

private fun day(calendar: JSONObject): Day? {
    if (!calendar.optBoolean("shown")) return null
    val events = calendar.getJSONArray("rows").objects().map { Event(it.getString("title"), it.getString("time"), it.getBoolean("now"), it.optJSONObject("join")?.let { join -> Does(join.getString("spoken"), null, join.getJSONObject("call")) }) }
    return Day(calendar.getString("title"), calendar.words("note"), calendar.optJSONObject("ask")?.let(::does), events)
}

/** The parts of the core's state that the phone screen shows. */
internal fun phone(part: (String) -> JSONObject): PhoneState {
    val (bar, page, tabs) = listOf(part("bar"), part("page"), part("tabs"))
    val shown = listOf("tabs", "tiles").flatMap { tabs.optJSONArray(it).objects() }.firstOrNull { it.getString("id") == tabs.words("active") }
    return PhoneState(
        look = look(part("theme")),
        address = if (page.getBoolean("empty")) null
        else Address(bar.getString("shortHost"), bar.getString("label"), bar.words("warning"), page.getBoolean("secure"), bar.getBoolean("glass"), bar.getJSONObject("shield").getString("label")),
        ground = page.words("tone")?.takeIf { part("json").words("id") == null }?.let(::rgba),
        mode = mark(page, "mode"),
        tab = tabs.words("active"),
        loading = bar.getBoolean("loading"),
        tabs = bar.getString("tabsLabel"),
        picture = shown?.words("still"),
        folded = bar.getBoolean("folded"),
        atEnd = bar.getBoolean("atEnd"),
        leftHanded = bar.getBoolean("leftHanded"),
        plus = bar.getBoolean("plus"),
        scene = scene(part("start")),
        start = start(part("start")),
        sheet = sheet(part("suggestions")),
        picking = page.optJSONObject("picking")?.let { it.getJSONObject("stop").run { Picking(it.getString("label"), getString("label"), getJSONObject("call")) } },
        size = page.optJSONObject("size")?.let { Sized(it.getString("label"), it.getInt("width"), it.getInt("height")) },
        playing = playing(part("media")),
        day = day(part("calendar")),
        tip = bar.optJSONObject("tip")?.let { Does(it.getString("text"), null, it.getJSONObject("call")) },
        swipes = bar.optBoolean("swipes"),
        beside = bar.getJSONObject("beside").let { Beside(it.words("previous"), it.words("next")) },
        back = bar.getBoolean("back"),
        forward = bar.getBoolean("forward"),
        burner = bar.getBoolean("burner"),
        shares = bar.getBoolean("share"),
        split = page.optJSONObject("split")?.let(::split),
        document = document(part("json")),
    )
}

internal fun menu(rows: Any?): List<Held> = (rows as? JSONArray).objects().filter { it.has("label") }.map {
    Held(it.getString("label"), it.optBoolean("enabled", true), it.optString("id"), it.optBoolean("checked"), items = menu(it.optJSONArray("items")))
}
