// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

import androidx.compose.runtime.MutableState
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONArray
import org.json.JSONObject

/** The library behind [Core], which decides everything. */
interface Library {
    fun call(command: String): String?
    fun image(name: String): ByteArray?
    fun frame(width: Float, height: Float, seconds: Float, pointer: FloatArray?, still: Boolean): FloatArray?
}

/** What the platform does for [Core]: the web views and the effects that are not the chrome's. */
interface Platform {
    /** The parts an answer changed, already in place. */
    fun changed(parts: JSONObject)
    fun views(views: JSONArray)
    fun effect(effect: JSONObject)
}

/** The browser's state, and its commands. Main thread only. */
class Core(private val library: Library, private val platform: Platform) {
    private val parts = HashMap<String, MutableState<JSONObject>>()
    private val waiting = ArrayDeque<JSONObject>()
    private var taking = false

    private val early = ArrayList<JSONObject>()

    /** Carries out the effects in [CHROME], those from before the chrome was there first. */
    var effects: (JSONObject) -> Unit = { early += it }
        set(value) {
            field = value
            early.toList().also { early.clear() }.forEach(value)
        }

    /** Whether a screen reader or the like is on. */
    var assisted by mutableStateOf(false)
        internal set

    /** Closes the topmost screen when the user goes back. */
    var closeScreen: () -> Unit = {}

    fun part(name: String): State<JSONObject> = entry(name)

    private fun entry(name: String) = parts.getOrPut(name) { mutableStateOf(JSONObject()) }

    fun call(command: JSONObject): Any? {
        val answer = JSONObject(library.call(command.toString()) ?: return null)
        take(answer)
        return answer.opt("result").takeUnless { it == JSONObject.NULL }
    }

    fun call(name: String, vararg fields: Pair<String, Any?>): Any? =
        call(JSONObject().put("do", name).also { for ((field, value) in fields) it.put(field, value ?: JSONObject.NULL) })

    fun image(name: String): ByteArray? = library.image(name)

    fun frame(width: Float, height: Float, seconds: Float, pointer: FloatArray?, still: Boolean): FloatArray =
        library.frame(width, height, seconds, pointer, still) ?: FloatArray(0)

    /** Goes back by one step; false when nothing is left and the system leaves Tarn. */
    fun back(): Boolean {
        if (!part("prompts").value.isNull("card")) {
            call("refuse")
            return true
        }
        when (call("back")) {
            "screen" -> closeScreen()
            "leave" -> return false
        }
        return true
    }

    /** A command a web view gives rise to. It waits while an answer is taken in, so no older list of views follows a newer one. */
    internal fun event(command: JSONObject) {
        if (taking) waiting += command else tell(command)
    }

    /** The size the extension's pop-up on screen asks for, in dp. */
    var popupSize by mutableStateOf<Pair<Double, Double>?>(null)
        internal set

    private fun tell(command: JSONObject) {
        val answer = call(command)
        if (command.optString("name") == POPUP_SIZE && answer is JSONArray) popupSize = answer.getDouble(0) to answer.getDouble(1)
    }

    internal fun take(answer: JSONObject) {
        val outer = taking
        taking = true
        try {
            val changed = answer.optJSONObject("parts") ?: JSONObject()
            for (name in changed.keys()) if (name != VIEWS) entry(name).value = changed.optJSONObject(name) ?: JSONObject()
            platform.changed(changed)
            changed.optJSONArray(VIEWS)?.let(platform::views)
            val wanted = answer.optJSONArray("effects") ?: JSONArray()
            for (at in 0 until wanted.length()) {
                val effect = wanted.getJSONObject(at)
                if (effect.optString("do") in CHROME) effects(effect) else platform.effect(effect)
            }
        } finally {
            taking = outer
        }
        while (!taking) tell(waiting.removeFirstOrNull() ?: break)
    }

    private companion object {
        const val VIEWS = "views"
        val CHROME = setOf("show", "pickFile", "ask")
        const val POPUP_SIZE = "extensionPopupSize"
    }
}
