// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.tablet

import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.widget.FrameLayout
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.saveable.LocalSaveableStateRegistry
import androidx.compose.runtime.saveable.SaveableStateRegistry
import androidx.compose.ui.node.RootForTest
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import dev.tarn.android.Shelled
import dev.tarn.android.cards.Runner
import dev.tarn.android.phone.Growers
import dev.tarn.android.shell.Chrome
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PAGE
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.Platform
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class TabletTest {
    private val runner = Runner.instance
    private val saved = SaveableStateRegistry(emptyMap()) { true }

    @Test
    fun theCommandCardTeachesTheKeyboardNothingAndSavesNothing() {
        val (core, chrome) = shown { it.call("field", "new" to false) }
        val info = EditorInfo()
        val end = SystemClock.uptimeMillis() + 5_000
        while (SystemClock.uptimeMillis() < end && !typed(chrome, info)) SystemClock.sleep(50)
        assertNotEquals(0, info.imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
        runner.waitForIdleSync()
        assertEquals("morrow", core.part("suggestions").value.getString("text"))
        val state = main { saved.performSave() }
        assertFalse("$state", state.toString().contains("morrow"))
        main { core.call("cancel") }
    }

    @Test
    fun aSwipeOverTheSidebarTurnsToTheSpaceBeside() {
        val (core, chrome) = shown { it.call("burner") }
        fun spaces() = core.part("spaces").value.getJSONArray("spaces").let { all -> (0 until all.length()).map(all::getJSONObject) }
        fun burner() = main { spaces().single { it.getBoolean("shown") }.getBoolean("burner") }
        try {
            assertTrue(burner())
            runner.waitForIdleSync()
            SystemClock.sleep(800)
            val dp = chrome.resources.displayMetrics.density
            val down = SystemClock.uptimeMillis()
            for (step in 0..11) {
                val action = when (step) { 0 -> MotionEvent.ACTION_DOWN; 11 -> MotionEvent.ACTION_UP; else -> MotionEvent.ACTION_MOVE }
                main { MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, (30 + minOf(step, 10) * 20) * dp, 400 * dp, 0).let { chrome.dispatchTouchEvent(it); it.recycle() } }
                SystemClock.sleep(16)
            }
            val end = SystemClock.uptimeMillis() + 5_000
            while (SystemClock.uptimeMillis() < end && burner()) SystemClock.sleep(50)
            assertFalse(burner())
        } finally {
            main { core.call("space", "ix" to spaces().first { !it.getBoolean("burner") }.getInt("ix")) }
        }
    }

    @Test
    fun aTabCarriedJustAfterASwipeLeavesTheSidebarInPlace() {
        val (core, chrome) = shown {
            it.call("burner")
            it.call("event", "view" to tab(it), "name" to "committed", "data" to JSONObject("""{"url": "https://one.test/", "title": "One"}"""))
        }
        try {
            runner.waitForIdleSync()
            SystemClock.sleep(800)
            val dp = chrome.resources.displayMetrics.density
            fun row() = main { nodes(chrome).first { it.config.getOrNull(SemanticsProperties.Selected) == true && SemanticsActions.OnLongClick in it.config }.boundsInRoot }
            val home = row()
            val y = home.center.y
            fun send(down: Long, action: Int, x: Float, y: Float, mouse: Boolean) = main {
                val tool = MotionEvent.PointerProperties().apply { id = 0; toolType = if (mouse) MotionEvent.TOOL_TYPE_MOUSE else MotionEvent.TOOL_TYPE_FINGER }
                val at = MotionEvent.PointerCoords().also { it.x = x; it.y = y; it.pressure = 1f }
                val buttons = if (mouse && action != MotionEvent.ACTION_UP) MotionEvent.BUTTON_PRIMARY else 0
                val source = if (mouse) InputDevice.SOURCE_MOUSE else InputDevice.SOURCE_TOUCHSCREEN
                MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, 1, arrayOf(tool), arrayOf(at), 0, buttons, 1f, 1f, 0, 0, source, 0).let { chrome.dispatchTouchEvent(it); it.recycle() }
            }
            val swipe = SystemClock.uptimeMillis()
            send(swipe, MotionEvent.ACTION_DOWN, 60 * dp, 400 * dp, false)
            for (step in 1..10) {
                SystemClock.sleep(16)
                send(swipe, MotionEvent.ACTION_MOVE, (60 + step * 8) * dp, 400 * dp, false)
            }
            assertNotEquals(home.left, row().left)
            send(swipe, MotionEvent.ACTION_UP, 140 * dp, 400 * dp, false)
            val drag = SystemClock.uptimeMillis()
            send(drag, MotionEvent.ACTION_DOWN, home.center.x, y, true)
            for (step in 1..4) send(drag, MotionEvent.ACTION_MOVE, home.center.x, y + step * 12 * dp, true)
            SystemClock.sleep(1500)
            send(drag, MotionEvent.ACTION_UP, home.center.x, y, true)
            SystemClock.sleep(500)
            assertEquals(home.left, row().left, 1f)
        } finally {
            main { leave(core) }
        }
    }

    @Test
    fun theClosingQuestionOpensFromTheButtonOfTheSpaces() {
        val (core, chrome) = shown({ core, stage -> Chrome(core, stage) }) { it.call("burner") }
        try {
            main {
                core.call("event", "view" to tab(core), "name" to "download", "data" to JSONObject("""{"id": "asked", "state": "started", "name": "held.zip"}"""))
            }
            SystemClock.sleep(800)
            main { core.call("private", "on" to false) }
            SystemClock.sleep(800)
            val (dots, question) = main {
                val all = nodes(chrome)
                all.first { node -> node.config.getOrNull(SemanticsProperties.ContentDescription)?.any { it.startsWith("Spaces, ") } == true }.boundsInRoot to
                    all.first { it.config.getOrNull(SemanticsProperties.PaneTitle) == "Close the private space?" }.boundsInRoot
            }
            val apart = maxOf(dots.top - question.bottom, question.top - dots.bottom)
            assertTrue("$question lies $apart from $dots", apart < 48 * chrome.resources.displayMetrics.density)
        } finally {
            main { leave(core) }
        }
    }

    private fun tab(core: Core) = tablet { core.part(it).value }.phone.tab

    private fun leave(core: Core) = core.call("private", "on" to false, "confirmed" to true)

    private fun nodes(chrome: ComposeView): List<SemanticsNode> {
        fun all(node: SemanticsNode): List<SemanticsNode> = listOf(node) + node.children.flatMap(::all)
        return all((chrome.getChildAt(0) as RootForTest).semanticsOwner.unmergedRootSemanticsNode)
    }

    private fun shown(prepare: (Core) -> Unit) = shown({ core, stage -> Tablet(core, stage, tablet { core.part(it).value }, Growers(), PAGE) {} }, prepare)

    private fun shown(content: @Composable (Core, PageStage) -> Unit, prepare: (Core) -> Unit): Pair<Core, ComposeView> {
        val activity = Runner.activity
        return main {
            val core = Core(Shelled, nowhere)
            core.take(Shelled.open())
            core.call("size", "width" to 1280, "height" to 800)
            core.call("front", "screen" to "page", "page" to true)
            prepare(core)
            val stage = PageStage(activity)
            val chrome = ComposeView(activity)
            chrome.setContent { CompositionLocalProvider(LocalSaveableStateRegistry provides saved) { content(core, stage) } }
            val root = FrameLayout(activity)
            root.addView(stage)
            root.addView(chrome)
            activity.setContentView(root)
            core to chrome
        }
    }

    private fun typed(chrome: ComposeView, info: EditorInfo) = main {
        val keyboard = (chrome.getChildAt(0) as? ViewGroup)?.onCreateInputConnection(info)
        keyboard?.commitText("morrow", 1) == true
    }

    private fun <T> main(act: () -> T): T {
        var result: Result<T>? = null
        runner.runOnMainSync { result = runCatching(act) }
        return result!!.getOrThrow()
    }

    private companion object {
        val nowhere = object : Platform {
            override fun changed(parts: JSONObject) = Unit
            override fun views(views: JSONArray) = Unit
            override fun effect(effect: JSONObject) = Unit
        }
    }
}
