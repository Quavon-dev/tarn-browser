// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.cards

import android.content.res.AssetManager
import android.util.Xml
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import org.xmlpull.v1.XmlPullParser

@Composable
internal fun Glyph(name: String, size: Dp, color: Color) {
    val assets = LocalContext.current.assets
    val path = remember(name) { outline(assets, name) }
    Canvas(Modifier.size(size)) {
        scale(this.size.width / 24, pivot = Offset.Zero) { drawPath(path, color, style = Stroke(1.75f, cap = StrokeCap.Round, join = StrokeJoin.Round)) }
    }
}

internal fun outline(assets: AssetManager, name: String) = Path().apply {
    assets.open("$name.svg").use { file ->
        val xml = Xml.newPullParser().apply { setInput(file, null) }
        fun number(name: String) = xml.getAttributeValue(null, name)?.toFloat() ?: 0f
        while (xml.next() != XmlPullParser.END_DOCUMENT) {
            if (xml.eventType != XmlPullParser.START_TAG) continue
            when (xml.name) {
                "path" -> addPath(PathParser().parsePathString(xml.getAttributeValue(null, "d")).toPath())
                "circle" -> addOval(Rect(Offset(number("cx"), number("cy")), number("r")))
                "rect" -> addRoundRect(RoundRect(Rect(Offset(number("x"), number("y")), Size(number("width"), number("height"))), CornerRadius(number("rx"))))
                "line" -> {
                    moveTo(number("x1"), number("y1"))
                    lineTo(number("x2"), number("y2"))
                }
                "polyline", "polygon" -> addPath(PathParser().parsePathString("M" + xml.getAttributeValue(null, "points") + if (xml.name == "polygon") "z" else "").toPath())
            }
        }
    }
}
