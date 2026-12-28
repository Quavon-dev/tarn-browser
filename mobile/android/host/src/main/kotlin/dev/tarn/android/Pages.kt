// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android

import android.content.Context
import android.graphics.Outline
import android.view.Gravity
import android.view.View
import android.view.ViewOutlineProvider
import android.widget.FrameLayout
import androidx.compose.ui.geometry.Rect
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import kotlin.math.roundToInt
import org.json.JSONArray
import org.json.JSONObject

/** The web views the core asks for, with the props it gives them and no decision of their own. */
internal class Pages(private val stage: PageStage, private val noPersonalizedLearning: Boolean, private val core: Core) {
    private class Held(val born: Long, val host: PageHost, val holder: FrameLayout, var place: List<Double>? = null, var shape: Pair<Side?, Float>? = null)

    private val held = LinkedHashMap<String, Held>()

    init {
        stage.pages.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> stage.post { held.values.forEach(::lay) } }
        stage.onPageSize = { held.values.forEach(::lay) }
    }

    fun show(views: JSONArray) {
        val wanted = (0 until views.length()).map(views::getJSONObject).associateBy { it.getString("view") }
        for (name in held.keys.filter { held[it]?.born != wanted[it]?.getLong("born") }) held.remove(name)?.let(::drop)
        for ((name, view) in wanted) {
            val page = held.getOrPut(name) { make(name, view.getString("kind"), view.getLong("born")) }
            val props = view.getJSONArray("props")
            for (at in 0 until props.length()) {
                val prop = props.getJSONArray(at)
                val value = plain(prop.opt(1))
                when (val key = prop.getString(0)) {
                    "shown" -> page.holder.visibility = if (value == true) View.VISIBLE else View.GONE
                    "pane" -> {
                        page.place = (value as? List<*>)?.filterIsInstance<Double>()
                        lay(page)
                    }
                    else -> page.host.setProp(key, value)
                }
            }
        }
    }

    fun command(view: String, name: String, args: Any?) {
        held[view]?.host?.command(name, plain(args))
    }

    fun destroy() {
        held.values.toList().also { held.clear() }.forEach(::drop)
    }

    private fun drop(page: Held) {
        page.host.destroy()
        (page.holder.parent as? FrameLayout)?.removeView(page.holder)
    }

    private fun make(name: String, kind: String, born: Long): Held {
        val back = object : PageHost.Holder {
            override fun getContext(): Context = stage.context

            override fun emit(event: String, data: MutableMap<String, Any?>?) =
                core.event(JSONObject().put("do", "event").put("view", name).put("name", event).put("data", JSONObject(data.orEmpty())))
        }
        val host = when (kind) {
            "extension" -> ExtensionPage(back)
            "mini" -> MiniActivity.create(back, core)
            else -> TarnWebView(back, noPersonalizedLearning)
        }
        if (kind == "page" || kind == "peek") host.setProp("drawnMenus", true)
        val holder = FrameLayout(stage.context)
        holder.visibility = View.GONE
        holder.addView(host.view())
        val layer = if (kind == "page" || kind == "browse") stage.pages else stage.sheets
        if (kind == "browse") aside(holder) else holder.tag = name
        stage.tell(holder)
        layer.addView(holder, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT, Gravity.TOP or Gravity.LEFT))
        return Held(born, host, holder)
    }

    /** A page only the assistant or a live clip reads is laid out like any other, or it would not load, but past the edge of the stage. */
    private fun aside(holder: FrameLayout) {
        holder.translationX = FAR
        holder.descendantFocusability = FrameLayout.FOCUS_BLOCK_DESCENDANTS
        holder.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
    }

    /** A split's pane covers its share of the stage, any other page all of it, or a size it is shown at. */
    private fun lay(page: Held) {
        if (page.holder.parent !== stage.pages) return
        val params = page.holder.layoutParams as FrameLayout.LayoutParams
        val room = stage.pages.run { Rect(0f, 0f, (width - paddingLeft - paddingRight).toFloat(), (height - paddingTop - paddingBottom).toFloat()) }
        val share = page.place?.takeIf { it.size == 4 && room.width > 0 && room.height > 0 }
        val full = FrameLayout.LayoutParams.MATCH_PARENT
        val density = stage.resources.displayMetrics.density
        val size = stage.pageSize?.takeIf { share == null && room.width > 0 && room.height > 0 }
        var scale = 1f
        val next = share?.let { place -> stage.page(place.map(Double::toFloat), room).run { listOf(left, top, width, height).map(Float::roundToInt) } }
            ?: size?.let {
                val at = stage.fitted(it)
                scale = at.width / (it.width * density)
                listOf(at.left - stage.pages.paddingLeft, at.top - stage.pages.paddingTop, at.width, at.height).map(Float::toInt)
            }
            ?: listOf(0, 0, full, full)
        page.host.setProp("pageScale", scale)
        val mirrored = stage.layoutDirection == View.LAYOUT_DIRECTION_RTL
        page.round(
            when {
                share == null -> Side.NONE.takeIf { stage.frame.page > 0 && size == null }
                stage.beside == 0 -> Side.NONE
                !mirrored && share[0] < 0.001 -> Side.LEFT
                mirrored && share[0] + share[2] > 0.999 -> Side.RIGHT
                else -> Side.NONE
            },
            stage.frame.corner * density,
        )
        if (next == listOf(params.leftMargin, params.topMargin, params.width, params.height)) return
        params.leftMargin = next[0]
        params.topMargin = next[1]
        params.width = next[2]
        params.height = next[3]
        page.holder.layoutParams = params
    }

    /** The side of a pane that goes on beneath the sidebar. */
    private enum class Side { NONE, LEFT, RIGHT }

    /** Rounds the corners of a pane, except where it goes on beneath the sidebar. */
    private fun Held.round(square: Side?, corner: Float) {
        if (square to corner == shape) return
        shape = square to corner
        holder.clipToOutline = square != null
        holder.outlineProvider = if (square == null) ViewOutlineProvider.BACKGROUND else object : ViewOutlineProvider() {
            override fun getOutline(view: View, outline: Outline) {
                val past = corner.roundToInt()
                outline.setRoundRect(if (square == Side.LEFT) -past else 0, 0, view.width + if (square == Side.RIGHT) past else 0, view.height, corner)
            }
        }
    }

    companion object {
        private const val FAR = 100_000f

        fun plain(value: Any?): Any? = when (value) {
            null, JSONObject.NULL -> null
            is JSONObject -> value.keys().asSequence().associateWith { plain(value.opt(it)) }
            is JSONArray -> (0 until value.length()).map { plain(value.opt(it)) }
            is Int -> value.toLong()
            else -> value
        }
    }
}
