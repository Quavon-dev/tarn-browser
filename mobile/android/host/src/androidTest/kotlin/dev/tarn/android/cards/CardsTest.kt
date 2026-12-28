// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.cards

import android.graphics.Rect
import android.os.Bundle
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.EditorInfo
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.LocalSaveableStateRegistry
import androidx.compose.runtime.saveable.SaveableStateRegistry
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.node.RootForTest
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleRegistry
import dev.tarn.android.Shelled
import dev.tarn.android.phone.chrome
import dev.tarn.android.settings.Acts
import dev.tarn.android.settings.Files
import dev.tarn.android.settings.LocalActs
import dev.tarn.android.settings.LocalCore
import dev.tarn.android.settings.LocalLook
import dev.tarn.android.settings.Look
import dev.tarn.android.settings.Row
import dev.tarn.android.settings.Trail
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.Library
import dev.tarn.android.shell.Platform
import kotlinx.coroutines.MainScope
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

private const val WAITS = 2_000L

class CardsTest {
    private val runner = Runner.instance
    private val activity get() = Runner.activity
    private val sent = mutableListOf<JSONObject>()
    private val core = Core(
        object : Library {
            override fun call(command: String): String {
                sent += JSONObject(command)
                return "{}"
            }

            override fun image(name: String): ByteArray? = null

            override fun frame(width: Float, height: Float, seconds: Float, pointer: FloatArray?, still: Boolean): FloatArray? = null
        },
        nowhere,
    )
    private var menu by mutableStateOf(false)
    private val saved = SaveableStateRegistry(emptyMap()) { true }
    private lateinit var chrome: ComposeView

    @Before
    fun open() {
        activity
    }

    @Test
    fun allowWaitsAndTheRefusalDoesNot() {
        show()
        ask(card("a"))
        tap("Allow")
        assertEquals("too early", 0, sent.size)
        ready()
        tap("Allow")
        assertEquals(listOf(true), accepted())
        ask(card("b").put("site", "https://b.test"))
        tap("Don’t Allow")
        assertEquals(listOf(true, false), accepted())
    }

    @Test
    fun theWaitStartsAnewWhenTheCardChanges() {
        show()
        ask(card("a"))
        ready()
        ask(card("a").put("site", "https://other.test"))
        tap("Allow")
        assertEquals("the same id with other words is another question", 0, sent.size)
        ready()
        val notice = JSONObject("""{"text": "Pop-up blocked", "tone": "warning", "actions": [], "secure": true, "ms": null, "behind": [], "id": 1}""")
        ask(card("a").put("site", "https://other.test"), notice)
        tap("Allow")
        assertEquals("a notice above moves the card", 0, sent.size)
        ready()
        tap("Allow")
        assertEquals(listOf(true), accepted())
    }

    @Test
    fun alwaysHoldsTheRefusalBackToo() {
        show()
        ask(card("a"))
        tap("Always")
        tap("Don’t Allow")
        assertEquals(0, sent.size)
        ready()
        tap("Don’t Allow")
        assertEquals(listOf(false), accepted())
        assertTrue(sent.single().getBoolean("remember"))
    }

    @Test
    fun touchesThroughAnotherAppsWindowDoNothing() {
        show()
        ask(card("a"))
        ready()
        tap("Allow", MotionEvent.FLAG_WINDOW_IS_OBSCURED)
        tap("Don’t Allow", MotionEvent.FLAG_WINDOW_IS_OBSCURED)
        node(part("prompts").getString("covered"))
        tap("Allow", MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED)
        assertEquals(0, sent.size)
        tap("Don’t Allow", MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED)
        assertEquals("a refusal stays possible beside another window", listOf(false), accepted())
        ready()
        tap("Allow")
        assertEquals(listOf(false, true), accepted())
    }

    @Test
    fun typedTextIsNeverSavedNorCarriedOver() {
        show()
        ask(signIn("a"))
        type("User name", "tarn")
        type("Password", "secret")
        val state = main { saved.performSave() }
        assertFalse("$state", state.toString().contains("tarn") || state.toString().contains("secret"))
        val bundle = Bundle()
        main { runner.callActivityOnSaveInstanceState(activity, bundle) }
        assertTrue("$bundle", bundle.isEmpty)
        // Saving marks the activity as stopped, which halts all drawing in this test and the next ones.
        main { (activity.lifecycle as LifecycleRegistry).currentState = Lifecycle.State.RESUMED }
        tap("Sign In")
        assertEquals("tarn secret", sent.single().run { "${getString("user")} ${getString("password")}" })
        ask(signIn("b"))
        tap("Sign In")
        assertEquals(" ", sent.last().run { "${getString("user")} ${getString("password")}" })
    }

    @Test
    fun aPasswordReachesNoAccessibilityService() {
        show()
        ask(signIn("a"))
        type("User name", "tarn")
        type("Password", "secret")
        fun said(node: SemanticsNode): String = node.config.joinToString { "${it.value}" } + node.children.joinToString(transform = ::said)
        val tree = main { said((host() as RootForTest).semanticsOwner.unmergedRootSemanticsNode) }
        assertTrue(tree, "tarn" in tree && "\u2022".repeat(6) in tree)
        assertFalse(tree, "secret" in tree)
        assertFalse("secret" in seen())
    }

    @Test
    fun theKeyboardLearnsNothing() {
        show()
        ask(signIn("a"))
        for (field in listOf("User name", "Password")) {
            tap(field, field = true)
            val info = until("a keyboard for $field") {
                main { EditorInfo().takeIf { info -> host().onCreateInputConnection(info) != null } }
            }
            assertNotEquals(0, info.imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
        }
        assertFalse("the system fills in and stores nothing", main { host().isImportantForAutofill })
    }

    @Test
    fun autofillStaysOutWithAndWithoutACard() {
        show()
        fun offered() = main { host().isImportantForAutofill }
        assertFalse("nothing asked", offered())
        ask(signIn("a"), JSONObject("""{"text": "Pop-up blocked", "tone": "warning", "actions": [], "secure": true, "ms": null, "behind": [], "id": 1}"""))
        assertFalse("a notice and a card", offered())
        ask(signIn("a"))
        assertFalse("the notice went", offered())
    }

    @Test
    fun aPendingInstallWaitsAndIgnoresCoveredTouches() {
        val row = """{"kind": "question", "key": "consent", "title": "Install Notes?", "lines": ["Reads no site."], "acts": [
            {"label": "Install", "main": true, "waits": $WAITS, "call": {"do": "installExtension", "accept": true}},
            {"label": "Cancel", "call": {"do": "dropExtension", "accept": false}}]}"""
        show {
            val acts = remember { Acts(core, Trail {}, Files(activity, MainScope()), activity, MainScope()) }
            CompositionLocalProvider(LocalLook provides Look(part("theme")), LocalActs provides acts, LocalCore provides core) { Box(Modifier.safeDrawingPadding()) { Row(JSONObject(row)) } }
        }
        node("Install Notes?")
        tap("Install")
        assertEquals("too early", 0, sent.size)
        ready()
        tap("Install", MotionEvent.FLAG_WINDOW_IS_OBSCURED)
        tap("Cancel", MotionEvent.FLAG_WINDOW_IS_OBSCURED)
        node(part("prompts").getString("covered"))
        ready()
        tap("Install", MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED)
        assertEquals("another app lies above", 0, sent.size)
        tap("Install")
        assertEquals(listOf(true), accepted())
    }

    @Test
    fun aNoticeThatStaysWaitsBehindAMenu() {
        show()
        val notice = JSONObject("""{"id": 1, "text": "Tab closed", "tone": "info", "actions": [], "secure": false, "ms": null, "behind": []}""")
        main {
            menu = true
            core.take(JSONObject().put("parts", JSONObject().put("prompts", part("prompts").put("card", JSONObject.NULL).put("notice", notice))))
        }
        runner.waitForIdleSync()
        SystemClock.sleep(300)
        assertFalse(seen(), "Tab closed" in seen())
        main { menu = false }
        node("Tab closed")
        assertTrue(sent.toString(), sent.isEmpty())
    }

    @Test
    fun backRefuses() = main {
        val core = Core(Shelled, nowhere)
        core.call("front", "screen" to "page", "page" to true)
        core.call("open", "text" to "https://a.test/", "new" to true)
        val tab = core.part("tabs").value.getString("active")
        core.call("event", "view" to tab, "name" to "external", "data" to JSONObject(mapOf("url" to "tel:1", "origin" to "https://a.test")))
        assertEquals("external", core.part("prompts").value.getJSONObject("card").getString("kind"))
        assertTrue(core.back())
        assertTrue(core.part("prompts").value.isNull("card"))
        core.call("close", "tab" to tab)
        Unit
    }

    @Test
    fun everyIconDraws() {
        val assets = activity.assets
        for (file in assets.list("")!!.filter { it.endsWith(".svg") }) assertFalse(file, outline(assets, file.removeSuffix(".svg")).isEmpty)
    }

    private fun show(content: @Composable () -> Unit = { Cards(core, PaddingValues(), PaddingValues(), 0.dp, {}, null, false, menu) { 0f } }) = main {
        core.take(JSONObject().put("parts", JSONObject().put("theme", part("theme")).put("page", part("page")).put("prompts", part("prompts").put("card", JSONObject.NULL))))
        chrome = chrome(activity)
        chrome.setContent { CompositionLocalProvider(LocalSaveableStateRegistry provides saved) { content() } }
        activity.setContentView(chrome)
    }

    private fun part(name: String) = JSONObject(runner.context.assets.open("$name.json").use { it.readBytes().decodeToString() })

    private fun card(id: String): JSONObject {
        val card = part("prompts").getJSONObject("card").put("id", id)
        card.getJSONArray("buttons").getJSONObject(1).put("waits", WAITS)
        return card
    }

    private fun signIn(id: String) = card(id).put("kind", "credentials").put("title", "Sign in").put("site", "https://$id.test").put("lasts", false).put(
        "fields",
        JSONArray("""[{"name": "user", "label": "User name", "value": "", "secret": false}, {"name": "password", "label": "Password", "value": "", "secret": true}]"""),
    ).put("buttons", JSONArray("""[{"label": "Sign In", "main": true, "waits": 0, "call": {"do": "answer", "accept": true, "id": "$id"}}]"""))

    private fun ask(card: JSONObject, notice: JSONObject? = null) {
        main { core.take(JSONObject().put("parts", JSONObject().put("prompts", part("prompts").put("card", card).put("notice", notice ?: JSONObject.NULL)))) }
        node(card.getString("site"))
        notice?.let { node(it.getString("text")) }
        runner.waitForIdleSync()
    }

    private fun ready() = SystemClock.sleep(WAITS + 300)

    private fun accepted() = sent.map { it.getBoolean("accept") }

    private fun host() = chrome.getChildAt(0) as ViewGroup

    private fun children(node: AccessibilityNodeInfo) = (0 until node.childCount).mapNotNull(node::getChild)

    private fun named(node: AccessibilityNodeInfo, label: String) = node.text?.toString() == label || node.contentDescription?.toString() == label

    private fun node(label: String, field: Boolean = false): AccessibilityNodeInfo = until("“$label” on the screen") {
        fun find(node: AccessibilityNodeInfo?): AccessibilityNodeInfo? = when {
            node == null -> null
            if (field) node.isEditable && children(node).any { named(it, label) } else named(node, label) -> node
            else -> children(node).firstNotNullOfOrNull(::find)
        }
        find(runner.uiAutomation.rootInActiveWindow)
    }

    private fun type(field: String, text: String) {
        val typed = Bundle().apply { putCharSequence(AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE, text) }
        assertTrue(node(field, true).performAction(AccessibilityNodeInfo.ACTION_SET_TEXT, typed))
        runner.waitForIdleSync()
    }

    private fun tap(label: String, flags: Int = 0, field: Boolean = false) {
        val at = Rect().also { node(label, field).getBoundsInScreen(it) }
        val down = SystemClock.uptimeMillis()
        for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) main {
            val finger = MotionEvent.PointerProperties().apply { toolType = MotionEvent.TOOL_TYPE_FINGER }
            val place = MotionEvent.PointerCoords().apply {
                x = at.exactCenterX()
                y = at.exactCenterY()
                pressure = 1f
            }
            val event = MotionEvent.obtain(down, SystemClock.uptimeMillis(), action, 1, arrayOf(finger), arrayOf(place), 0, 0, 1f, 1f, 0, 0, InputDevice.SOURCE_TOUCHSCREEN, flags)
            activity.window.decorView.dispatchTouchEvent(event)
            event.recycle()
        }
        runner.waitForIdleSync()
    }

    private fun seen(): String {
        val words = mutableListOf<String>()
        fun note(node: AccessibilityNodeInfo?) {
            if (node == null) return
            words += "${node.className} ${node.text} ${node.contentDescription} ${node.isEditable}"
            children(node).forEach(::note)
        }
        note(runner.uiAutomation.rootInActiveWindow)
        return words.joinToString("; ")
    }

    private fun <T> main(act: () -> T): T {
        var result: Result<T>? = null
        runner.runOnMainSync { result = runCatching(act) }
        return result!!.getOrThrow()
    }

    private fun <T : Any> until(what: String, look: () -> T?): T {
        val end = SystemClock.uptimeMillis() + 5_000
        var found = look()
        while (found == null && SystemClock.uptimeMillis() < end) {
            SystemClock.sleep(50)
            found = look()
        }
        assertNotNull("no $what in ${seen()}", found)
        return found!!
    }

    private companion object {
        val nowhere = object : Platform {
            override fun changed(parts: JSONObject) = Unit
            override fun views(views: JSONArray) = Unit
            override fun effect(effect: JSONObject) = Unit
        }
    }
}
