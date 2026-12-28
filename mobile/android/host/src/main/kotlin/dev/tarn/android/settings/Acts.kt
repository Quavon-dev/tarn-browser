// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.settings

import android.content.ClipboardManager
import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext
import dev.tarn.android.Keys
import dev.tarn.android.shell.Core
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject

/** Sends the calls of rows to the core, with what the user picked for them, and asks what the core wants answered first. */
internal class Acts(private val core: Core, private val trail: Trail, private val files: Files, private val context: Context, private val scope: CoroutineScope, private val back: () -> Unit = trail::back) {
    class Asked(val question: JSONObject, val call: JSONObject)

    var asked by mutableStateOf<Asked?>(null)

    fun run(act: JSONObject) {
        val opens = act.words("opens")
        val pick = act.optJSONObject("pick")
        when {
            opens != null -> trail.open(opens, act.words("row"))
            pick == null -> send(act.getJSONObject("call"))
            pick.getString("kind") == "clipboard" -> send(act.getJSONObject("call"), "text" to clipboard())
            else -> files.pick(pick) { path, name -> send(act.getJSONObject("call"), "path" to path, "name" to name) }
        }
    }

    fun send(call: JSONObject, vararg more: Pair<String, Any>): JSONObject? {
        val whole = JSONObject(call.toString())
        for ((name, value) in more) whole.put(name, value)
        val answer = core.call(whole) as? JSONObject ?: return null
        answer.optJSONObject("confirm")?.let { asked = Asked(it, whole) }
        if (answer.optBoolean("back")) back()
        return answer
    }

    /** Puts `key` straight into the device's key store, or takes the one there out of it; the core learns only that it changed. */
    fun keep(act: JSONObject, key: String?) {
        val account = act.getString("account")
        scope.launch {
            // The core has to learn of a changed key even when Settings closes meanwhile.
            withContext(NonCancellable) {
                val failed = withContext(Dispatchers.IO) { if (key == null) Keys.delete(account) else Keys.set(account, key) }
                send(act.getJSONObject("call"), "failed" to (failed ?: JSONObject.NULL))
            }
        }
    }

    fun answer(yes: Boolean) {
        val call = asked?.call ?: return
        asked = null
        if (yes) send(call, "confirmed" to true)
    }

    private fun clipboard() = context.getSystemService(ClipboardManager::class.java).primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString().orEmpty()
}

internal val LocalActs = staticCompositionLocalOf<Acts> { error("no acts") }

@Composable
internal fun rememberActs(core: Core, trail: Trail, back: () -> Unit = trail::back): Acts {
    val leave by rememberUpdatedState(back)
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val files = LocalFiles.current
    return remember(core, trail, files) { Acts(core, trail, files, context, scope) { leave() } }
}
