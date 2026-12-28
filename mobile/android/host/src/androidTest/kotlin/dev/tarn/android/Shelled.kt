// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android

import dev.tarn.android.shell.Library
import org.json.JSONObject

object Shelled : Library {
    /** A fresh session's whole state, for a core that has none of it. */
    fun open() = JSONObject().put("parts", JSONObject(Shell.open(Shell.last)!!).getJSONObject("parts"))

    override fun call(command: String): String? = Shell.call(Shell.last, command)
    override fun image(name: String): ByteArray? = Shell.image(Shell.last, name)
    override fun frame(width: Float, height: Float, seconds: Float, pointer: FloatArray?, still: Boolean): FloatArray? = Shell.frame(Shell.last, width, height, seconds, pointer, still)
}
