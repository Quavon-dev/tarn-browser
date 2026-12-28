// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import android.graphics.BlurMaskFilter
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.Shader
import android.graphics.Typeface
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.sin

internal const val PAINT = 6
private const val STOPS = 4

/** The colour the core packed into two numbers, as Android's ARGB. */
internal fun packed(frame: FloatArray, at: Int): Int {
    val (rg, ba) = frame[at].toInt() to frame[at + 1].toInt()
    return (ba and 0xff shl 24) or (rg shl 8) or (ba shr 8)
}

/** How many numbers the shape at [at] takes. */
internal fun length(frame: FloatArray, at: Int) =
    when (frame[at].toInt()) {
        0 -> 6 + PAINT
        1 -> 4 + PAINT
        2 -> 8
        3 -> 7 + frame[at + 6].toInt()
        4 -> 8
        5 -> 6 + 2 * STOPS
        else -> frame.size - at
    }

/** The ends of a CSS gradient line of [angle] degrees through a [w] by [h] box around the origin. */
internal fun ends(angle: Float, w: Float, h: Float): FloatArray {
    val turn = Math.toRadians(angle.toDouble())
    val (x, y) = sin(turn).toFloat() to -cos(turn).toFloat()
    val half = (abs(w * x) + abs(h * y)) / 2
    return floatArrayOf(-x * half, -y * half, x * half, y * half)
}

/** Draws the shapes the core gives for a backdrop, in dp. */
internal class Painter {
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG)
    private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
    private val letters = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.MONOSPACE }
    private val veil = Paint(Paint.ANTI_ALIAS_FLAG)

    fun draw(canvas: Canvas, frame: FloatArray, ground: Int) {
        var at = 0
        while (at < frame.size) {
            draw(canvas, frame, at, ground)
            at += length(frame, at)
        }
    }

    private fun draw(canvas: Canvas, f: FloatArray, at: Int, ground: Int) {
        when (f[at].toInt()) {
            0 -> {
                val (w, h) = f[at + 3] to f[at + 4]
                paint(f, at + 6, f[at + 1] + w / 2, f[at + 2] + h / 2, w, h, hypot(w, h) / 2)
                canvas.drawRoundRect(f[at + 1], f[at + 2], f[at + 1] + w, f[at + 2] + h, f[at + 5], f[at + 5], fill)
            }
            1 -> {
                val r = f[at + 3]
                paint(f, at + 4, f[at + 1], f[at + 2], 2 * r, 2 * r, r)
                canvas.drawCircle(f[at + 1], f[at + 2], r, fill)
            }
            2 -> {
                stroke.strokeWidth = f[at + 5]
                stroke.color = packed(f, at + 6)
                canvas.drawLine(f[at + 1], f[at + 2], f[at + 3], f[at + 4], stroke)
            }
            3 -> {
                letters.textSize = f[at + 3]
                letters.color = packed(f, at + 4)
                val text = String(IntArray(f[at + 6].toInt()) { f[at + 7 + it].toInt() }, 0, f[at + 6].toInt())
                canvas.drawText(text, f[at + 1], f[at + 2] - letters.ascent(), letters)
            }
            4 -> {
                veil.color = ground
                veil.alpha = (f[at + 6] * 255).toInt().coerceIn(0, 255)
                veil.maskFilter = if (f[at + 7] > 0) BlurMaskFilter(f[at + 7] / 2, BlurMaskFilter.Blur.NORMAL) else null
                canvas.drawRoundRect(f[at + 1], f[at + 2], f[at + 1] + f[at + 3], f[at + 2] + f[at + 4], f[at + 5], f[at + 5], veil)
            }
            5 -> {
                val own = packed(f, at + 4)
                val colors = IntArray(STOPS) { own and 0xffffff or (((own ushr 24) * f[at + 7 + 2 * it]).toInt() shl 24) }
                fill.color = Color.BLACK
                fill.shader = RadialGradient(f[at + 1], f[at + 2], maxOf(f[at + 3], 0.01f), colors, FloatArray(STOPS) { f[at + 6 + 2 * it] }, Shader.TileMode.CLAMP)
                canvas.drawCircle(f[at + 1], f[at + 2], f[at + 3], fill)
            }
        }
    }

    private fun paint(f: FloatArray, at: Int, x: Float, y: Float, w: Float, h: Float, radius: Float) {
        val (from, to) = packed(f, at + 1) to packed(f, at + 3)
        fill.color = if (f[at].toInt() == 0) from else Color.BLACK
        fill.shader = when (f[at].toInt()) {
            1 -> ends(f[at + 5], w, h).let { LinearGradient(x + it[0], y + it[1], x + it[2], y + it[3], from, to, Shader.TileMode.CLAMP) }
            2 -> RadialGradient(x, y, maxOf(radius, 0.01f), from, to, Shader.TileMode.CLAMP)
            else -> null
        }
    }
}
