// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Picture
import android.graphics.Shader
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.vector.PathParser
import kotlin.math.ceil
import org.w3c.dom.Element
import org.w3c.dom.Node

private fun Element.number(name: String, otherwise: Float = 0f) = getAttribute(name).toFloatOrNull() ?: otherwise

private fun Node.elements() = List(childNodes.length, childNodes::item).filterIsInstance<Element>()

/** The lake as the core draws it: an SVG of rectangles, paths, groups and vertical gradients. */
internal fun lake(svg: Element): Picture {
    val picture = Picture()
    val canvas = picture.beginRecording(ceil(svg.number("width")).toInt(), ceil(svg.number("height")).toInt())
    val gradients = svg.elements().filter { it.tagName == "defs" }.flatMap { it.elements() }.associate { "url(#${it.getAttribute("id")})" to gradient(it) }
    val paint = Paint(Paint.ANTI_ALIAS_FLAG)

    fun draw(of: Element) {
        if (of.tagName == "g") {
            if (of.hasAttribute("opacity")) canvas.saveLayerAlpha(null, share(of.number("opacity"))) else canvas.save()
            place(canvas, of.getAttribute("transform"))
            of.elements().forEach(::draw)
            return canvas.restore()
        }
        val fill = of.getAttribute("fill")
        paint.shader = gradients[fill]
        paint.color = if (fill.startsWith("#")) solid(fill) else Color.BLACK
        paint.alpha = share(of.number("fill-opacity", 1f))
        when (of.tagName) {
            "rect" -> {
                val (x, y) = of.number("x") to of.number("y")
                canvas.drawRect(x, y, x + of.number("width"), y + of.number("height"), paint)
            }
            "path" -> canvas.drawPath(PathParser().parsePathString(of.getAttribute("d")).toPath().asAndroidPath(), paint)
        }
    }
    svg.elements().filter { it.tagName != "defs" }.forEach(::draw)
    picture.endRecording()
    return picture
}

private fun share(of: Float) = (of * 255).toInt()

private fun solid(hex: String) = Color.parseColor(if (hex.length == 4) "#" + hex.drop(1).map { "$it$it" }.joinToString("") else hex)

private fun gradient(of: Element): Shader {
    val stops = of.elements()
    val colors = stops.map { solid(it.getAttribute("stop-color")) and 0xffffff or (share(it.number("stop-opacity", 1f)) shl 24) }
    return LinearGradient(0f, of.number("y1"), 0f, of.number("y2"), colors.toIntArray(), stops.map { it.number("offset") }.toFloatArray(), Shader.TileMode.CLAMP)
}

private val STEP = Regex("""(translate|scale)\(([^)]*)\)""")

private fun place(canvas: Canvas, transform: String) {
    for ((_, step, numbers) in STEP.findAll(transform).map { it.groupValues }) {
        val by = numbers.trim().split(' ').map(String::toFloat)
        if (step == "scale") canvas.scale(by[0], by.getOrElse(1) { by[0] }) else canvas.translate(by[0], by.getOrElse(1) { 0f })
    }
}
