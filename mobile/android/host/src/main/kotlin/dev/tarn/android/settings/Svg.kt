// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.settings

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.Picture
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.Typeface
import androidx.compose.ui.graphics.asAndroidPath
import androidx.compose.ui.graphics.vector.PathParser
import javax.xml.parsers.DocumentBuilderFactory
import org.w3c.dom.Element
import org.w3c.dom.Node

/** What Tarn's own drawings use of SVG: its icons, the lake and the Shield card. */
internal fun picture(svg: String): Picture {
    val root = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(svg.byteInputStream()).documentElement
    val picture = Picture()
    val box = numbers(root.getAttribute("viewBox"))
    val canvas = picture.beginRecording(root.number("width", box.getOrElse(2) { 0f }).toInt(), root.number("height", box.getOrElse(3) { 0f }).toInt())
    Drawing(root).draw(canvas)
    picture.endRecording()
    return picture
}

private fun Node.elements() = List(childNodes.length, childNodes::item).filterIsInstance<Element>()

private fun Element.words(name: String) = getAttribute(name).ifEmpty { null }

private fun Element.number(name: String, otherwise: Float = 0f) = getAttribute(name).toFloatOrNull() ?: otherwise

private val STEP = Regex("""(\w+)\(([^)]*)\)""")
private val GAP = Regex("""[\s,]+""")

private fun numbers(text: String) = text.trim().split(GAP).mapNotNull(String::toFloatOrNull)

private fun matrix(transform: String) = Matrix().apply {
    for ((_, step, within) in STEP.findAll(transform).map { it.groupValues }) {
        val by = numbers(within)
        when (step) {
            "translate" -> preTranslate(by[0], by.getOrElse(1) { 0f })
            "scale" -> preScale(by[0], by.getOrElse(1) { by[0] })
            "rotate" -> preRotate(by[0], by.getOrElse(1) { 0f }, by.getOrElse(2) { 0f })
        }
    }
}

private fun solid(hex: String) = Color.parseColor(if (hex.length == 4) "#" + hex.drop(1).map { "$it$it" }.joinToString("") else hex)

private class Drawing(private val root: Element) {
    private val named = HashMap<String, Element>()

    init {
        fun note(of: Element) {
            of.words("id")?.let { named["url(#$it)"] = of }
            of.elements().forEach(::note)
        }
        note(root)
    }

    fun draw(canvas: Canvas) = root.elements().forEach { draw(canvas, it, Style().of(root)) }

    private fun draw(canvas: Canvas, of: Element, outer: Style) {
        if (of.tagName == "defs") return
        val style = outer.of(of)
        val opacity = of.number("opacity", 1f)
        if (opacity < 1f) canvas.saveLayerAlpha(null, share(opacity)) else canvas.save()
        of.words("transform")?.let { canvas.concat(matrix(it)) }
        of.words("clip-path")?.let(named::get)?.let { clip -> canvas.clipPath(Path().apply { clip.elements().mapNotNull(::shape).forEach(::addPath) }) }
        when (of.tagName) {
            "g" -> of.elements().forEach { draw(canvas, it, style) }
            "text" -> text(canvas, of, style)
            else -> shape(of)?.let { path ->
                paint(style.fill, style.fillOpacity, path)?.let { canvas.drawPath(path, it) }
                paint(style.stroke, style.strokeOpacity, path)?.let {
                    it.style = Paint.Style.STROKE
                    it.strokeWidth = style.width
                    if (style.round) {
                        it.strokeCap = Paint.Cap.ROUND
                        it.strokeJoin = Paint.Join.ROUND
                    }
                    of.words("stroke-dasharray")?.let { dash -> it.pathEffect = DashPathEffect(numbers(dash).toFloatArray(), 0f) }
                    canvas.drawPath(path, it)
                }
            }
        }
        canvas.restore()
    }

    private fun text(canvas: Canvas, of: Element, style: Style) {
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        paint.color = solid(style.fill ?: return)
        paint.alpha = share(style.fillOpacity)
        paint.textSize = of.number("font-size", 12f)
        paint.typeface = if (of.number("font-weight", 400f) >= 600) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
        paint.textAlign = when (of.getAttribute("text-anchor")) {
            "middle" -> Paint.Align.CENTER
            "end" -> Paint.Align.RIGHT
            else -> Paint.Align.LEFT
        }
        canvas.drawText(of.textContent, of.number("x"), of.number("y"), paint)
    }

    private fun shape(of: Element): Path? = when (of.tagName) {
        "path" -> PathParser().parsePathString(of.getAttribute("d")).toPath().asAndroidPath()
        "rect" -> Path().apply {
            val (x, y) = of.number("x") to of.number("y")
            val corner = of.number("rx", of.number("ry"))
            addRoundRect(RectF(x, y, x + of.number("width"), y + of.number("height")), corner, corner, Path.Direction.CW)
        }
        "circle" -> Path().apply { addCircle(of.number("cx"), of.number("cy"), of.number("r"), Path.Direction.CW) }
        "line" -> Path().apply {
            moveTo(of.number("x1"), of.number("y1"))
            lineTo(of.number("x2"), of.number("y2"))
        }
        "polyline", "polygon" -> Path().apply {
            numbers(of.getAttribute("points")).chunked(2).forEachIndexed { at, (x, y) -> if (at == 0) moveTo(x, y) else lineTo(x, y) }
            if (of.tagName == "polygon") close()
        }
        else -> null
    }

    private fun paint(color: String?, opacity: Float, over: Path): Paint? {
        if (color == null) return null
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        if (color.startsWith("url(")) paint.shader = gradient(named[color] ?: return null, over) else paint.color = solid(color)
        paint.alpha = share(opacity)
        return paint
    }

    private fun gradient(of: Element, over: Path): Shader {
        val stops = of.elements()
        val colors = stops.map { solid(it.getAttribute("stop-color")) and 0xffffff or (share(it.number("stop-opacity", 1f)) shl 24) }.toIntArray()
        val at = stops.map { it.number("offset") }.toFloatArray()
        val shader =
            if (of.tagName == "radialGradient") RadialGradient(of.number("cx"), of.number("cy"), of.number("r"), colors, at, Shader.TileMode.CLAMP)
            else LinearGradient(of.number("x1"), of.number("y1"), of.number("x2", 1f), of.number("y2"), colors, at, Shader.TileMode.CLAMP)
        val place = matrix(of.getAttribute("gradientTransform"))
        if (of.getAttribute("gradientUnits") != "userSpaceOnUse") {
            val bounds = RectF().also { over.computeBounds(it, true) }
            place.postScale(bounds.width(), bounds.height())
            place.postTranslate(bounds.left, bounds.top)
        }
        shader.setLocalMatrix(place)
        return shader
    }

    private fun share(of: Float) = (of * 255).toInt().coerceIn(0, 255)
}

private data class Style(
    val fill: String? = "#000000",
    val fillOpacity: Float = 1f,
    val stroke: String? = null,
    val strokeOpacity: Float = 1f,
    val width: Float = 1f,
    val round: Boolean = false,
) {
    fun of(element: Element) = Style(
        (element.words("fill") ?: fill).takeUnless { it == "none" },
        element.number("fill-opacity", fillOpacity),
        (element.words("stroke") ?: stroke).takeUnless { it == "none" },
        element.number("stroke-opacity", strokeOpacity),
        element.number("stroke-width", width),
        round || element.getAttribute("stroke-linecap") == "round",
    )
}
