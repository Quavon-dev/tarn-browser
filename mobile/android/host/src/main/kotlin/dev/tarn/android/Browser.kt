// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android

import android.animation.ValueAnimator
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.res.Configuration
import android.net.Uri
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.view.Gravity
import android.view.KeyEvent
import android.view.View
import android.view.ViewTreeObserver
import android.view.accessibility.AccessibilityManager
import android.webkit.WebView
import android.widget.FrameLayout
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.core.graphics.toColorInt
import androidx.core.view.WindowCompat
import dev.tarn.android.glass.Finish
import dev.tarn.android.phone.chrome
import dev.tarn.android.shell.Chrome
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.Haptics
import dev.tarn.android.shell.Library
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.Platform
import dev.tarn.android.shell.keys
import org.json.JSONArray
import org.json.JSONObject

/** One activity's browser: the core in `libtarn.so`, its web views and the chrome above them. */
internal class Browser(private val activity: ShellActivity, noPersonalizedLearning: Boolean) : Platform {
    private val owner = Shell.owner()
    private val library = object : Library {
        override fun call(command: String) = Shell.call(owner, command)
        override fun image(name: String) = Shell.image(owner, name)
        override fun frame(width: Float, height: Float, seconds: Float, pointer: FloatArray?, still: Boolean) = Shell.frame(owner, width, height, seconds, pointer, still)
    }
    private val core = Core(library, this)
    private val stage = PageStage(activity)
    private val pages = Pages(stage, noPersonalizedLearning, core)
    private val root = FrameLayout(activity)
    private val haptics = Haptics(root) { core.part("theme").value.optBoolean("haptics") }
    private var front = false
    private var switching = false
    private val taken = HashSet<Int>()
    private var beats = 0L
    private val beat = Runnable { onBeat() }
    private val back = object : OnBackPressedCallback(true) {
        override fun handleOnBackPressed() {
            if (core.back()) return
            isEnabled = false
            activity.onBackPressedDispatcher.onBackPressed()
            isEnabled = true
        }
    }

    private val reader = activity.getSystemService(AccessibilityManager::class.java)
    private val read = AccessibilityManager.TouchExplorationStateChangeListener { tellAppearance(activity.resources.configuration) }
    private val assists = AccessibilityManager.AccessibilityStateChangeListener { core.assisted = it }

    init {
        val whole = FrameLayout.LayoutParams.MATCH_PARENT
        root.addView(stage, whole, whole)
        val state = Shell.open(owner)
        if (state != null) core.take(JSONObject(state))
        Host.spoken = null
        current = this
        val window = activity.resources.configuration
        tellAppearance(window)
        reader.addTouchExplorationStateChangeListener(read)
        core.assisted = reader.isEnabled
        reader.addAccessibilityStateChangeListener(assists)
        tellWindow(window)
        val chrome = if (state != null) chrome(activity).apply { setContent { Chrome(core, stage) } } else TextView(activity).apply {
            gravity = Gravity.CENTER
            text = NO_DATA
        }
        root.addView(chrome, whole, whole)
        root.addOnLayoutChangeListener { _, left, top, right, bottom, oldLeft, oldTop, oldRight, oldBottom ->
            if (right - left != oldRight - oldLeft || bottom - top != oldBottom - oldTop) tellSize(right - left, bottom - top)
        }
        activity.setContentView(root)
        root.viewTreeObserver.addOnPreDrawListener(object : ViewTreeObserver.OnPreDrawListener {
            override fun onPreDraw(): Boolean {
                root.viewTreeObserver.removeOnPreDrawListener(this)
                root.post(TarnApp::screenDrawn)
                return true
            }
        })
        activity.onBackPressedDispatcher.addCallback(back)
    }

    /** A key of a hardware keyboard, before the page and the chrome see it. True where Tarn takes it. */
    fun key(event: KeyEvent): Boolean {
        val down = event.action == KeyEvent.ACTION_DOWN
        if (!down) {
            if (switching && (event.keyCode == KeyEvent.KEYCODE_CTRL_LEFT || event.keyCode == KeyEvent.KEYCODE_CTRL_RIGHT)) {
                switching = false
                run("switch")
            }
            return taken.remove(event.keyCode)
        }
        val keys = keys(KeyEvent.keyCodeToString(event.keyCode), event.isCtrlPressed, event.isAltPressed, event.isShiftPressed, event.isMetaPressed) ?: return false
        val focused = activity.currentFocus
        val typing = focused is WebView || focused?.onCheckIsTextEditor() == true
        val answer = core.call("key", "keys" to keys, "again" to (event.repeatCount > 0), "typing" to typing)
        val covered = keys == "escape" && stage.importantForAccessibility == View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        switching = answer == "held"
        if (answer == "back" || answer != true && covered) activity.onBackPressedDispatcher.onBackPressed() else if (answer != true && !switching) return false
        taken += event.keyCode
        return true
    }

    /** Ctrl+Z that the page had no use for undoes in Tarn. */
    private fun unused(event: KeyEvent) {
        if (event.action == KeyEvent.ACTION_DOWN && event.keyCode == KeyEvent.KEYCODE_Z && event.isCtrlPressed && !event.isShiftPressed && !event.isAltPressed && !event.isMetaPressed) {
            run("key", "keys" to "ctrl+z", "typing" to false)
        }
    }

    private fun run(name: String, vararg fields: Pair<String, Any?>) = core.call(name, *fields)

    /** Tells the window's size before anything is laid out at it: the page would lie beside a sidebar that is about to go. */
    fun tellWindow(configuration: Configuration) {
        run("size", "width" to configuration.screenWidthDp, "height" to configuration.screenHeightDp)
    }

    private fun tellSize(width: Int, height: Int) {
        val density = activity.resources.displayMetrics.density
        root.post { run("size", "width" to width / density, "height" to height / density) }
    }

    fun tellAppearance(configuration: Configuration) {
        val opaque = Build.VERSION.SDK_INT < 31 || Settings.Global.getInt(activity.contentResolver, NO_BLUR, 0) == 1
        run("appearance", "light" to (configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK != Configuration.UI_MODE_NIGHT_YES), "opaque" to opaque, "frosts" to true, "still" to !ValueAnimator.areAnimatorsEnabled(), "reads" to reader.isTouchExplorationEnabled)
    }

    fun front(on: Boolean) {
        front = on
        if (on) tellAppearance(activity.resources.configuration)
        tick()
        Host.MAIN.removeCallbacks(beat)
        Host.MAIN.postDelayed(beat, if (on) FRONT_MS else BEHIND_MS)
    }

    fun away() {
        run("away")
    }

    private fun tick() {
        run("tick", "on" to front)
    }

    private fun onBeat() {
        beats++
        if (!front || beats % TICKS == 0L) tick()
        if (front && beats % TICKS == 0L) run("media")
        if (front && beats % LOOKS == 0L) {
            val state = Host.deviceState()
            val pressure = when (state and 3) {
                2 -> "critical"
                1 -> "warn"
                else -> "normal"
            }
            run("device", "pressure" to pressure, "saving" to (state and 4 != 0))
            run("extensions")
        }
        Host.MAIN.postDelayed(beat, if (front) FRONT_MS else BEHIND_MS)
    }

    fun openSpaceFile(path: String) {
        run("spaceFile", "path" to path)
    }

    fun close() {
        if (current == this) {
            current = null
            Host.spoken = null
            Host.stopSpeaking("")
        }
        Host.MAIN.removeCallbacks(beat)
        back.remove()
        reader.removeTouchExplorationStateChangeListener(read)
        reader.removeAccessibilityStateChangeListener(assists)
        pages.destroy()
        Shell.close(owner)
    }

    override fun changed(parts: JSONObject) {
        parts.optJSONObject("theme")?.let {
            Finish.follow(it)
            follow(it)
        }
        if (Host.privateSession == null) parts.optJSONObject("page")?.let { activity.picture(it.isNull("cover")) }
        parts.optJSONObject("prompts")?.let { root.filterTouchesWhenObscured = !it.isNull("card") }
    }

    override fun views(views: JSONArray) = pages.show(views)

    /** The window's own share of the theme: its ground, the ink of the system bars and the wallpaper. */
    private fun follow(theme: JSONObject) {
        val light = when (theme.optString("over")) {
            "light" -> true
            "dark" -> false
            else -> theme.getBoolean("light")
        }
        WindowCompat.getInsetsController(activity.window, root).run {
            isAppearanceLightStatusBars = light
            isAppearanceLightNavigationBars = light
        }
        val seeThrough = theme.getBoolean("seeThrough")
        Host.setSeeThrough(if (seeThrough) "on" else "")
        root.setBackgroundColor(if (seeThrough) 0 else argb(theme.getJSONObject("colors").getString("page")))
    }

    override fun effect(effect: JSONObject) {
        when (effect.getString("do")) {
            "command" -> pages.command(effect.getString("view"), effect.getString("name"), effect.opt("args"))
            "servers" -> effect.getJSONArray("views").run { for (at in 0 until length()) pages.command(getString(at), effect.getString("name"), effect.opt("args")) }
            "later" -> Host.MAIN.postDelayed({ if (current == this) core.call(effect.getJSONObject("call")) }, effect.getLong("ms"))
            "open" -> open(effect.getString("url"))
            "share" -> Host.share(effect.getString("url"))
            "copy" -> activity.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(null, effect.getString("text")))
            "say" -> activity.window.decorView.announceForAccessibility(effect.getString("text"))
            "haptic" -> haptics.play(effect.getString("kind"))
            "shareFile" -> if (!Host.shareFile(effect.getString("path"))) run("shareFailed")
            "speech" -> speech(effect)
            "pickFolder" -> pickFolder(effect.getJSONObject("call"))
            "confirmOwner" -> confirmOwner(effect.getString("reason"))
            "translate" -> translate(effect)
        }
    }

    private fun speech(effect: JSONObject) {
        when (effect.getString("act")) {
            "pause" -> Host.pauseSpeaking("")
            "resume" -> Host.resumeSpeaking("")
            "stop" -> Host.stopSpeaking("")
            else -> {
                Host.spoken = Runnable { if (current == this) run("speech", "state" to "ended") }
                Host.speak(effect.getString("text"))
                poll({ Host.speechState().takeIf { it != Host.SPEECH_PENDING } }) { if (it == Host.SPEECH_FAILED) run("speech", "state" to "failed") }
            }
        }
    }

    private fun open(url: String) {
        try {
            activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
        } catch (_: ActivityNotFoundException) {
            Hooks.log("no app opens the address")
        } catch (_: SecurityException) {
            Hooks.log("the app refuses the address")
        }
    }

    private fun confirmOwner(reason: String) {
        val request = Host.confirmOwner(reason).toString()
        poll({ Host.ownerState(request).takeIf { it != 0 } }) { run("trusted", "on" to (it == 1)) }
    }

    /** Sends `call` with the folder the user picks, which stays granted until the core releases it. */
    private fun pickFolder(call: JSONObject) {
        val request = Folders.pick()
        if (request == 0) return
        poll({ Folders.picked(request) }) { if (it.isNotEmpty()) core.call(call.put("folder", it)) }
    }

    private fun translate(effect: JSONObject) {
        val known = !effect.isNull("source") && !effect.isNull("target")
        val request = if (known) Host.startTranslation(effect.getJSONArray("texts").toString(), effect.getString("source"), effect.getString("target")) else null
        val until = SystemClock.elapsedRealtime() + TRANSLATION_MS
        poll({ if (request == null || SystemClock.elapsedRealtime() > until) "" else Host.translation(request) }) {
            run("translated", "tab" to effect.getString("tab"), "page" to effect.getString("page"), "start" to effect.getLong("start"), "answer" to it)
        }
    }

    private fun <T : Any> poll(ask: () -> T?, done: (T) -> Unit) {
        val answer = ask()
        when {
            current != this -> Unit
            answer != null -> root.post { if (current == this) done(answer) }
            else -> Host.MAIN.postDelayed({ poll(ask, done) }, POLL_MS)
        }
    }

    companion object {
        /** The system's own switch against see-through windows. */
        private const val NO_BLUR = "disable_window_blurs"
        private const val FRONT_MS = 1_000L
        private const val BEHIND_MS = 60_000L
        private const val TICKS = 2L
        private const val LOOKS = 5L
        private const val POLL_MS = 100L
        private const val TRANSLATION_MS = 35_000L
        private const val NO_DATA = "Tarn cannot open its data folder. Close Tarn and open it again."
        private var current: Browser? = null

        @JvmStatic
        fun wake() {
            current?.run("wake")
        }

        @JvmStatic
        fun unusedKey(event: KeyEvent) {
            current?.unused(event)
        }

        /** `#rrggbbaa`, as the core writes colours. */
        fun argb(color: String): Int = ("#" + color.substring(7) + color.substring(1, 7)).toColorInt()
    }
}
