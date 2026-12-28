// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import androidx.compose.runtime.Immutable
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import org.json.JSONObject

internal const val TILE = "tile"
internal const val PINNED = "pinned"
internal const val LOOSE = "tab"

@Immutable
internal data class Tab(
    val id: String,
    val title: String,
    val host: String,
    val icon: String?,
    val still: String?,
    val kind: String,
    val group: Long?,
    val folder: Long?,
    val unread: Boolean,
    val asleep: Boolean,
    val muted: Boolean,
    val spoken: String,
    val closes: String,
) {
    val site get() = Site(title, host, icon, null, command("activate", "tab" to id), tab = id)
}

/** A group of tabs, or with [folder] a folder of pinned ones. */
@Immutable
internal data class Cluster(val id: Long, val name: String, val icon: String, val folder: Boolean, val collapsed: Boolean, val tint: Color? = null, val spoken: String = name)

@Immutable
internal data class Space(val ix: Int, val name: String, val spoken: String, val tint: Color?, val glyph: String?, val opens: String, val shown: Boolean)

/** Something to do, or with [opens] a screen to open. */
@Immutable
internal data class Act(val label: String, val glyph: String, val call: JSONObject?, val opens: String?, val enabled: Boolean, val danger: Boolean, val count: String?, val id: String? = null, val pick: JSONObject? = null, val ring: Ring? = null)

/** How the overview lays the tabs out: beside each other as large cards, as small ones in rows, or as lines. */
internal enum class Arranged { CARDS, GRID, LIST }

/** The overview's tabs: [tiles] are the favourites, which have no card. */
@Immutable
internal data class Deck(
    val active: String?,
    val tiles: List<Tab>,
    val tabs: List<Tab>,
    val clusters: List<Cluster>,
    val spaces: List<Space>,
    val new: Act?,
    val private: Act?,
    val view: Arranged = Arranged.CARDS,
) {
    fun cluster(tab: Tab) = clusters.firstOrNull { if (it.folder) it.id == tab.folder else it.id == tab.group }
}

/** One place in the row of cards: a tab, or all tabs of a collapsed group. */
internal data class Card(val tabs: List<Tab>, val cluster: Cluster?, val at: Int, val of: Int) {
    val tab get() = tabs.first()
    val stack get() = cluster != null && cluster.collapsed && !cluster.folder
    val key get() = if (stack) "g${cluster?.id}" else tab.id
}

internal fun Deck.cards(): List<Card> {
    val within = tabs.groupBy(::cluster)
    val seen = HashSet<Cluster>()
    return tabs.mapNotNull { tab ->
        val cluster = cluster(tab)
        val all = if (cluster == null) listOf(tab) else within.getValue(cluster)
        if (cluster != null && cluster.collapsed && !cluster.folder) if (seen.add(cluster)) Card(all, cluster, 0, all.size) else null
        else Card(listOf(tab), cluster, all.indexOf(tab), all.size)
    }
}

/** Where a lifted tab would land. */
internal sealed interface Spot {
    /** Before the favourite at [at], or after the last. */
    data class Favourite(val at: Int) : Spot

    /** Among the pinned tabs, or for a pinned one back among the others. */
    data object Pin : Spot

    /** Beside the card [key]. */
    data class Beside(val key: String, val below: Boolean) : Spot
}

/** [cards] with that of the lifted [tab] at [spot]. */
internal fun moved(cards: List<Card>, tab: Tab, spot: Spot?): List<Card> {
    if (spot !is Spot.Beside) return cards
    val rest = cards.filter { it.key != tab.id }
    val at = rest.indexOfFirst { it.key == spot.key }
    if (at < 0) return cards
    val card = cards.firstOrNull { it.key == tab.id } ?: Card(listOf(tab), null, 0, 1)
    return rest.toMutableList().apply { add(if (spot.below) at + 1 else at, card) }
}

/** What dropping [tab] asks of the core: a place beside [target], or only a [kind]. */
internal data class Drop(val tab: String, val kind: String?, val target: String? = null, val below: Boolean = false) {
    val call get() = if (target == null) command("drop", "tab" to tab, "kind" to kind) else command("drop", "tab" to tab, "target" to target, "below" to below)
}

/** What puts [tab] at [spot], or null where it stays as it is. */
internal fun Deck.drop(tab: Tab, spot: Spot?): Drop? = when (spot) {
    null -> null
    Spot.Pin -> Drop(tab.id, if (tab.kind == PINNED) LOOSE else PINNED)
    is Spot.Favourite -> {
        val rest = tiles.filter { it.id != tab.id }
        when {
            tab in tiles && tiles.indexOf(tab) == spot.at -> null
            spot.at < rest.size -> Drop(tab.id, null, rest[spot.at].id)
            else -> Drop(tab.id, TILE)
        }
    }
    is Spot.Beside -> cards().firstOrNull { it.key == spot.key }?.let { card ->
        Drop(tab.id, null, (if (card.stack) card.tabs.last() else card.tab).id, spot.below || card.stack)
    }
}

/** The place among [favourites] for something held at [x]. */
internal fun favourite(x: Float, favourites: List<Rect>, mirrored: Boolean) = favourites.count { if (mirrored) it.center.x > x else it.center.x < x }

private fun JSONObject.id(name: String) = if (isNull(name)) null else getLong(name)

internal fun tab(row: JSONObject) =
    Tab(
        row.getString("id"),
        row.getString("title"),
        row.getString("host"),
        row.words("icon"),
        row.words("still"),
        row.getString("kind"),
        row.id("group"),
        row.id("folder"),
        row.getBoolean("unread"),
        row.getBoolean("asleep"),
        row.getBoolean("muted"),
        row.getString("spoken"),
        row.getString("closes"),
    )

internal fun act(act: JSONObject) =
    Act(act.getString("label"), act.optString("glyph"), act.optJSONObject("call"), act.words("opens"), act.optBoolean("enabled", true), act.optBoolean("danger"), act.words("count"), act.words("id"), act.optJSONObject("pick"), ring(act))

private fun cluster(row: JSONObject, folder: Boolean) = Cluster(row.getLong("id"), row.getString("name"), row.optString("icon"), folder, row.optBoolean("collapsed"), row.words("tint")?.let(::rgba), row.getString("spoken"))

private fun space(space: JSONObject): Space {
    val burner = space.getBoolean("burner")
    val glyph = if (burner) "flame" else if (space.getBoolean("private")) "hand" else null
    return Space(
        space.getInt("ix"),
        if (glyph == null) space.getString("name") else space.getString("label"),
        space.getString("spoken"),
        space.words("tint")?.let(::rgba),
        glyph,
        space.getString("opens"),
        space.getBoolean("shown"),
    )
}

internal fun shownSpaces(spaces: JSONObject) = spaces.optJSONArray("spaces").objects().filter { !it.getBoolean("hidden") || it.getBoolean("shown") }.map(::space)

internal fun deck(part: (String) -> JSONObject): Deck {
    val (tabs, spaces) = part("tabs") to part("spaces")
    val private = spaces.optJSONObject("leave") ?: spaces.optJSONObject("private")
    return Deck(
        tabs.words("active"),
        tabs.optJSONArray("tiles").objects().map(::tab),
        tabs.optJSONArray("tabs").objects().map(::tab),
        tabs.optJSONArray("groups").objects().map { cluster(it, false) } + tabs.optJSONArray("folders").objects().map { cluster(it, true) },
        shownSpaces(spaces),
        spaces.optJSONObject("new")?.let(::act),
        private?.let { Act(it.getString("label"), "eye-off", it.getJSONObject("call"), null, true, false, null) },
        Arranged.entries.firstOrNull { it.name.equals(tabs.optString("view"), true) } ?: Arranged.CARDS,
    )
}
