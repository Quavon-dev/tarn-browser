// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.phone

import android.graphics.Bitmap
import android.graphics.Canvas
import android.os.SystemClock
import android.widget.FrameLayout
import androidx.activity.OnBackPressedCallback
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.node.RootForTest
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getAllSemanticsNodes
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import dev.tarn.android.Shelled
import dev.tarn.android.cards.Runner
import dev.tarn.android.shell.Chrome
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.Platform
import dev.tarn.android.tablet.Pane
import dev.tarn.android.tablet.Split
import kotlinx.coroutines.MainScope
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PhoneTest {
    private val runner = Runner.instance
    private val activity = Runner.activity
    private val large = Density(activity.resources.displayMetrics.density, 2f)

    @Test
    fun aHostWithoutRoomKeepsItsEnd() {
        fun drawn(host: String): Bitmap {
            val shown = show { SiteName(host, 15f, Color.Black, Modifier.width(160.dp)) }
            return main { Bitmap.createBitmap(shown.width, shown.height, Bitmap.Config.ARGB_8888).also { shown.draw(Canvas(it)) } }
        }
        val start = "accounts.a-very-long-name-of-a-host"
        val host = drawn("$start.one.example")
        assertFalse("another end", host.sameAs(drawn("$start.two.example")))
        assertTrue("another start", host.sameAs(drawn("elsewhere.$start.one.example")))
    }

    @Test
    fun theNamesOfASplitAreLargeEnoughToTouch() {
        val core = main { Core(Shelled, nowhere).also { it.take(Shelled.open()) } }
        val look = main { phone { core.part(it).value }.look }
        val panes = listOf("Not Secure", null).mapIndexed { ix, warning -> Pane("$ix", ix == 0, listOf(ix / 2f, 0f, 0.5f, 1f), "$ix.example", "$ix.example", warning, null, warning == null) }
        val stage = main { PageStage(activity) }
        val slide = Slide(MainScope())
        val shown = show(stage) { Named(core, stage, look, Split(panes, emptyList()), slide, { _, _ -> }) {} }
        val touched = main { (shown.getChildAt(0) as RootForTest).semanticsOwner.getAllSemanticsNodes(true).filter { SemanticsActions.OnClick in it.config }.map { it.size } }
        assertEquals("$touched", 3, touched.size)
        val least = 48 * large.density - 1
        assertTrue("$touched", touched.all { it.width >= least && it.height >= least })
    }

    @Test
    fun backAnswersTheQuestionAboveWhatIsOpen() = backAnswers(411, 891, false)

    @Test
    fun backAnswersTheQuestionAboveWhatIsOpenOnATablet() = backAnswers(1280, 800, true)

    private fun backAnswers(width: Int, height: Int, tablet: Boolean) {
        val core = main { Core(Shelled, nowhere).also { it.take(Shelled.open()) } }
        val stage = main { PageStage(activity) }
        val back = object : OnBackPressedCallback(true) {
            override fun handleOnBackPressed() {
                core.back()
            }
        }
        fun asked() = !core.part("prompts").value.isNull("card")
        fun developer(on: Boolean) = core.call("setting", "act" to "set", "key" to "developer_tools", "on" to on)
        val tab = main {
            activity.onBackPressedDispatcher.addCallback(back)
            core.call("size", "width" to width, "height" to height)
            assertEquals(tablet, core.part("tablet").value.optBoolean("shown"))
            developer(true)
            core.call("open", "text" to "https://a.test/", "new" to true)
            core.part("tabs").value.getString("active")
        }
        val shown = show(stage) { Chrome(core, stage) }
        fun open() = main { (shown.getChildAt(0) as RootForTest).semanticsOwner.getAllSemanticsNodes(true).mapNotNull { it.config.getOrNull(SemanticsProperties.PaneTitle) } }
        fun settled(come: () -> Boolean) {
            runner.waitForIdleSync()
            SystemClock.sleep(800)
            val end = SystemClock.uptimeMillis() + SETTLES_MS
            while (!come() && SystemClock.uptimeMillis() < end) SystemClock.sleep(100)
        }
        try {
            for ((screen, title) in listOf("menu" to "Page Menu", "quickLink" to "Add Quick Link", "area" to null, "measure" to null, "tabs" to null)) {
                main { core.effects(JSONObject().put("do", "show").put("screen", screen)) }
                fun opened(panes: List<String>) = panes.isNotEmpty() && (title == null || title in panes)
                settled { opened(open()) }
                val before = open()
                assertTrue("$screen: $before", opened(before))
                main { core.call("event", "view" to tab, "name" to "external", "data" to JSONObject(mapOf("url" to "tel:1", "origin" to "https://a.test"))) }
                if (screen == "tabs") {
                    assertFalse("the tabs hold a question back", main(::asked))
                    continue
                }
                settled { main(::asked) }
                assertTrue(screen, main(::asked))
                main { activity.onBackPressedDispatcher.onBackPressed() }
                settled { !main(::asked) && open() == before }
                assertFalse("$screen: the question stays", main(::asked))
                assertEquals(screen, before, open())
                main { activity.onBackPressedDispatcher.onBackPressed() }
                settled { open() != before }
                assertFalse("$screen stays", open() == before)
            }
        } finally {
            main {
                back.remove()
                core.call("close", "tab" to tab)
                developer(false)
                activity.resources.configuration.let { core.call("size", "width" to it.screenWidthDp, "height" to it.screenHeightDp) }
            }
        }
    }

    private fun show(below: PageStage? = null, content: @Composable () -> Unit) = main {
        val shown = chrome(activity)
        shown.setContent { CompositionLocalProvider(LocalDensity provides large) { content() } }
        activity.setContentView(FrameLayout(activity).apply {
            below?.let(::addView)
            addView(shown)
        })
        shown
    }.also { runner.waitForIdleSync() }

    private fun <T> main(act: () -> T): T {
        var result: Result<T>? = null
        runner.runOnMainSync { result = runCatching(act) }
        return result!!.getOrThrow()
    }

    private companion object {
        const val SETTLES_MS = 10_000L
        val nowhere = object : Platform {
            override fun changed(parts: JSONObject) = Unit
            override fun views(views: JSONArray) = Unit
            override fun effect(effect: JSONObject) = Unit
        }
    }
}
