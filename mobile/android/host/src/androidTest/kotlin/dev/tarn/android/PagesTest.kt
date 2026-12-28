// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android

import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.InputMethodManager
import android.webkit.ClientCertRequest
import android.webkit.ServiceWorkerClient
import android.webkit.WebResourceError
import android.webkit.WebResourceRequest
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.EditText
import android.widget.FrameLayout
import androidx.core.view.children
import androidx.webkit.ProfileStore
import androidx.webkit.ProxyConfig
import androidx.webkit.ProxyController
import dev.tarn.android.cards.Runner
import dev.tarn.android.shell.Core
import dev.tarn.android.shell.PageStage
import dev.tarn.android.shell.Platform
import java.io.File
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketException
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.Principal
import java.security.PrivateKey
import java.security.cert.X509Certificate
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.KeyManagerFactory
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import kotlin.concurrent.thread
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Before
import org.junit.Test

private const val LOADS_S = 60L
private const val KEY_MS = 2_000L

/** Pages of the real web view. Each page's title says whether its script ran. */
class PagesTest {
    private val runner = Runner.instance
    private val activity get() = Runner.activity
    private val finished = LinkedBlockingQueue<Pair<String, String>>()
    private val files = listOf("one", "two", "long").associateWith { File(activity.cacheDir, "$it.html") }
    private lateinit var page: TarnWebView
    private var named = ""
    private var loading = false
    private val ends = LinkedBlockingQueue<Boolean>()
    private val refused = LinkedBlockingQueue<String>()
    private val popups = LinkedBlockingQueue<String>()
    private val signIns = LinkedBlockingQueue<String>()
    private val once = LinkedBlockingQueue<Boolean>()
    private val downloads = LinkedBlockingQueue<Map<String, Any?>>()
    private val saving = LinkedBlockingQueue<String>()
    private val untrusted = LinkedBlockingQueue<String>()
    private val emptied = LinkedBlockingQueue<Boolean>()
    private var goesBack = false
    private var stepsBack = false
    private var marked = false
    private val answered = CopyOnWriteArrayList<String>()
    private val shownUrls = CopyOnWriteArrayList<String>()

    @Before
    fun open() {
        for ((name, file) in files) file.writeText("<title>$name still</title>${if (name == "long") "<p style=height:9000px>" else ""}<p id=part>$name<script>document.title = '$name runs'</script>")
        main {
            val holder = object : PageHost.Holder {
                override fun getContext(): Context = activity

                override fun emit(event: String, data: MutableMap<String, Any?>?) {
                    if (event == "scrolled") ends += data!!["end"] as Boolean
                    if (event == "popup") popups += data!!["url"].toString()
                    if (event == "signInRefused") signIns += data!!["url"].toString()
                    if (event == "download" && data!!["state"] == "started") saving += data["id"].toString()
                    if (event == "download" && data!!["state"] in listOf("finished", "failed")) downloads += data
                    if (event == "certificate_error") untrusted += data!!["url"].toString()
                    if (event == "onlyDownloaded") emptied += true
                    if (event in listOf("committed", "finished", "stopped", "blocked")) marked = data!!["loading"] == true
                    if (event == "blocked") refused += data!!["reason"].toString()
                    if (event in listOf("committed", "finished")) goesBack = data!!["canGoBack"] == true
                    if (event == "committed") shownUrls += data!!["url"].toString()
                    if (event in listOf("history", "committed")) stepsBack = data!!["canGoBack"] == true
                    if (event == "committed") named = data!!["url"].toString().substringAfterLast('/')
                    if (event in listOf("committed", "finished", "stopped")) loading = data!!["loading"] == true
                    if (event == "finished") finished += data!!["url"].toString().substringAfterLast('/') to data["title"].toString()
                }
            }
            page = TarnWebView(holder, false)
            activity.findViewById<FrameLayout>(android.R.id.content).addView(page.view())
            page.setProp("tab", "test")
            page.setProp("profile", "private:0123456789abcdef0123456789abcdef")
        }
    }

    @After
    fun close() {
        main {
            (page.view().parent as FrameLayout).removeView(page.view())
            page.destroy()
        }
        files.values.forEach(File::delete)
    }

    @Test
    fun aReloadTakesTheLevelTheSiteHasNow() {
        for (part in listOf("", "#part")) {
            level("standard")
            load("one", part)
            assertEquals("one.html$part" to "one runs", shown())
            level("lockdown")
            assertEquals("one.html$part" to "one still", after("reload"))
            level("standard")
            assertEquals("one.html$part" to "one runs", after("reload"))
        }
    }

    @Test
    fun backAndForwardTakeTheLevelTheSiteHasNow() {
        level("standard")
        load("one")
        shown()
        load("two")
        assertEquals("two.html" to "two runs", shown())
        level("lockdown")
        assertEquals("one.html" to "one still", after("back"))
        assertEquals("two.html" to "two still", after("forward"))
    }

    @Test
    fun aPageDrawnAfterTheNextOneCameKeepsTheNextOnesAddress() {
        level("standard")
        load("one")
        shown()
        load("two")
        shown()
        main {
            val web = web(page.view())!!
            web.webViewClient.onPageCommitVisible(web, "file://${files.getValue("one").path}")
        }
        assertEquals("two.html", named)
    }

    @Test
    fun aStepWithinThePageTakesTheLevelTheSiteHasNow() {
        level("standard")
        load("one")
        shown()
        load("one", "#part")
        finished.poll(3, TimeUnit.SECONDS)
        level("lockdown")
        assertEquals("one.html" to "one still", after("back"))
    }

    @Test
    fun aPageThatFitsComesClearOfTheBarAndGoesBack() {
        level("standard")
        load("one")
        shown()
        // A page takes no touch before it is drawn first.
        assertEquals(true, (1..LOADS_S).firstNotNullOfOrNull { drag(900f, -20f) })
        assertEquals(false, drag(500f, 20f, -40f))
        assertEquals("the page slid away under the finger", null, ends.poll(1, TimeUnit.SECONDS))
    }

    @Test
    fun keysAndAReaderBringTheEndClearOfTheBarToo() {
        fun key(code: Int) = main { web(page.view())!!.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, code)) }
        fun told() = ends.poll(1, TimeUnit.SECONDS)
        level("standard")
        load("long")
        shown()
        assertEquals(true, (1..LOADS_S).firstNotNullOfOrNull { main { web(page.view())!!.scrollTo(0, 1_000_000) }; told() })
        val rose = drag(900f, -20f, 30f)
        assertEquals("the page rose under the finger", false, rose == false || generateSequence { told() }.contains(false))
        main { web(page.view())!!.scrollTo(0, 0) }
        assertEquals(false, told())
        load("one")
        shown()
        ends.clear()
        // Until the page is drawn first the view has the size of the one before.
        assertEquals(true, (1..LOADS_S).firstNotNullOfOrNull { key(KeyEvent.KEYCODE_PAGE_DOWN); told() })
        key(KeyEvent.KEYCODE_PAGE_UP)
        assertEquals(false, told())
    }

    @Test
    fun aRaisedPageStaysUpWhenItMovesJustAfterTheFingerLeft() {
        level("standard")
        load("long")
        shown()
        assertEquals(true, (1..LOADS_S).firstNotNullOfOrNull { main { web(page.view())!!.scrollTo(0, 1_000_000) }; ends.poll(1, TimeUnit.SECONDS) })
        touch(MotionEvent.ACTION_DOWN, 900f)
        for (at in 1..20) touch(MotionEvent.ACTION_MOVE, 900f - at * 20, at * 30f)
        touch(MotionEvent.ACTION_UP, 500f, 600f)
        main { web(page.view())!!.scrollBy(0, -10) }
        assertFalse("the page went down again", generateSequence { ends.poll(1, TimeUnit.SECONDS) }.contains(false))
    }

    @Test
    fun aPageAtHomeOpenedAnywayLoadsAgainAlsoAfterItsProcessEnded() = atHome { home ->
        open(home, opener = "https://example.com/")
        assertEquals("local_network", refused.poll(LOADS_S, TimeUnit.SECONDS))
        finished.clear()
        open(home, anyway = true)
        assertEquals("" to "home", shown())
        assertEquals("" to "home", after("reload"))
        main { web(page.view())!!.let { it.webViewClient.onRenderProcessGone(it, null) } }
        assertEquals("" to "home", after("reload"))
        assertEquals(null, refused.poll())
    }

    @Test
    fun aPageKeepsItsAddressWhileAnotherLoads() = atHome { home ->
        load("one")
        shown()
        open("${home}slow")
        main { goesOn("${home}next") }
        assertEquals("local_network", refused.poll(LOADS_S, TimeUnit.SECONDS))
    }

    @Test
    fun aPageThatCameWhileAnotherLoadsHasItsAddressAtOnce() = atHome { home ->
        open(home)
        shown()
        open("${home}slow")
        main {
            val web = web(page.view())!!
            web.webViewClient.doUpdateVisitedHistory(web, "https://example.com/other", false)
            goesOn("${home}next")
        }
        assertEquals("local_network", refused.poll(LOADS_S, TimeUnit.SECONDS))
        drawn("https://example.com/other")
        assertEquals("other", named)
    }

    @Test
    fun aLoadGoesOnWhileAnotherPageComes() = atHome { home ->
        load("one")
        shown()
        open("${home}slow")
        until { "GET /slow" in answered }
        came("https://example.com/other")
        drawn("https://example.com/other")
        assertEquals("other", named)
        main { assertEquals(false, goesOn("${home}next", redirect = true)) }
        assertEquals(null, refused.poll())
    }

    @Test
    fun aPageThatCameWhileAnotherLoadsHasTheLevelOfItsSite() = atHome { home ->
        fun picture(): Any? {
            var answer: Any? = null
            main { answer = web(page.view())!!.let { it.webViewClient.shouldInterceptRequest(it, asked("http://pictures.example.org/one.png", mainFrame = false)) } }
            return answer
        }
        load("one")
        shown()
        main { page.setProp("levels", mapOf("example.com" to "strict")) }
        open("${home}slow")
        assertEquals(null, picture())
        came("https://example.com/other")
        assertNotNull(picture())
        drawn("https://example.com/other")
        assertNotNull(picture())
    }

    @Test
    fun aPageAtLockdownRunsNoScriptsWhileAnotherLoadsAndThatOneStillComes() = atHome { home ->
        load("one")
        shown()
        main { page.setProp("levels", mapOf("example.com" to "lockdown")) }
        open("${home}once")
        assertNotNull(once.poll(LOADS_S, TimeUnit.SECONDS))
        finished.clear()
        main {
            val web = web(page.view())!!
            web.webViewClient.doUpdateVisitedHistory(web, "https://example.com/other", false)
            assertEquals(false, web.settings.javaScriptEnabled)
        }
        assertEquals("once" to "home", shown())
        main { assertEquals(true, web(page.view())!!.settings.javaScriptEnabled) }
        assertEquals(null, refused.poll())
    }

    @Test
    fun aPageThatChangedItsAddressKeepsItWhenALoadEndsWithoutAPage() = atHome { home ->
        for (way in listOf("stop", "none")) {
            open(home)
            shown()
            main { page.setProp("load", mapOf("url" to "$home${if (way == "stop") "slow" else "held"}", "seq" to ++seq, "anyway" to true)) }
            came("${home}moved-$way")
            assertEquals("a load is under way", "", named)
            if (way == "stop") main { page.command("stop", null) } else letGo.countDown()
            shown()
            runner.waitForIdleSync()
            assertEquals("moved-$way", named)
        }
    }

    @Test
    fun aFormThatIsRedirectedEndsItsLoad() = atHome { home ->
        open(home)
        shown()
        main { web(page.view())!!.evaluateJavascript("document.body.innerHTML = '<form method=post action=sent>'; document.forms[0].submit()", null) }
        assertEquals("took" to "home", shown())
        SystemClock.sleep(500)
        assertEquals("took" to false, named to loading)
    }

    @Test
    fun aLoadThatEndsWithoutAPageLeavesTheNextOneAlone() = atHome { home ->
        open(home)
        shown()
        for (path in listOf("slow", "slow")) open("$home$path").also { SystemClock.sleep(700) }
        came("${home}later")
        assertEquals("the second load goes on", "", named)
        open("${home}none")
        SystemClock.sleep(2000)
        came("${home}moved")
        SystemClock.sleep(300)
        assertEquals("moved" to false, named to loading)
    }

    @Test
    fun aSignInAtAnotherPortIsRefusedOutLoud() = atHome { home ->
        open(home)
        shown()
        atHome { other ->
            open("${other}locked")
            assertEquals("${other}locked", signIns.poll(LOADS_S, TimeUnit.SECONDS))
        }
    }

    @Test
    fun aCertificateAskedForAtAnotherPortIsRefusedOutLoud() = atHome { home ->
        open(home)
        shown()
        val silent = ServerSocket(0, 9, InetAddress.getByName("127.0.0.1"))
        open("https://127.0.0.1:${silent.localPort}/slow")
        runner.waitForIdleSync()
        var ignored = false
        main {
            web(page.view())!!.let {
                it.webViewClient.onReceivedClientCertRequest(it, object : ClientCertRequest() {
                    override fun getKeyTypes(): Array<String>? = null
                    override fun getPrincipals(): Array<Principal>? = null
                    override fun getHost() = "127.0.0.1"
                    override fun getPort() = silent.localPort
                    override fun proceed(key: PrivateKey?, chain: Array<X509Certificate>?) = Unit
                    override fun cancel() = Unit
                    override fun ignore() {
                        ignored = true
                    }
                })
            }
        }
        assertEquals(true to "https://127.0.0.1:${silent.localPort}/slow", ignored to signIns.poll())
        silent.close()
    }

    @Test
    fun aFormIsHeldToTheRulesOfALink() = outside { home, public ->
        for (code in listOf(307, 308, 302)) {
            sentHome(home, public, code)
            main { web(page.view())!!.url.let { assertEquals("$code $it", true, it in listOf("${public}form", "about:blank")) } }
            assertEquals("$code", true, named == "form" || named == "about:blank")
        }
    }

    @Test
    fun aFormAnsweredWithTheAddressOfAPageAtHomeStaysWhereItIs() = outside { home, public ->
        sentHome(home, public, 302)
        main { assertEquals("${public}form", web(page.view())!!.url) }
        assertEquals("form", named)
        assertEquals(true, answered.none { it.endsWith(" /hit") })
    }

    private fun sentHome(home: String, public: String, code: Int) {
        finished.clear()
        open("${public}form")
        assertEquals("form" to "home", shown())
        send("$public$code?${home}hit")
        assertEquals("$code", "local_network", refused.poll(LOADS_S, TimeUnit.SECONDS))
        SystemClock.sleep(1500)
    }

    @Test
    fun aFormIsLedToAnotherPublicPageAndTheUserGoesHome() = outside { home, public ->
        open("${public}form")
        shown()
        for (code in listOf(307, 308, 302)) {
            send("$public$code?http://other.test/took$code")
            assertEquals("took$code" to "home", shown())
        }
        main { web(page.view())!!.evaluateJavascript("location.href = '${public}302?http://other.test/linked'", null) }
        assertEquals("linked" to "home", shown())
        open("${home}typed")
        assertEquals("typed" to "home", shown())
        open("${public}302?${home}led")
        assertEquals("led" to "home", shown())
        send("${home}307?${home}sent-on")
        assertEquals("sent-on" to "home", shown())
        open("${public}form")
        shown()
        val closed = ServerSocket(0).use { it.localPort }
        val there = "http://127.0.0.1:$closed/"
        open(there)
        assertEquals("", generateSequence { shown().first }.first(String::isEmpty))
        var shows: String? = null
        until {
            main { shows = web(page.view())!!.url }
            shows == there
        }
        assertEquals(there, shows)
        assertEquals(null, refused.poll())
    }

    @Test
    fun aFormToTheAddressTheUserOpensIsStillThePages() = outside { home, public ->
        open("${public}form")
        shown()
        open("${home}slow")
        until { "GET /slow" in answered }
        main { assertNotNull(web(page.view())!!.let { it.webViewClient.shouldInterceptRequest(it, asked("${home}slow", method = "POST")) }) }
        assertEquals("local_network", refused.poll())
        main { assertEquals(false, goesOn("${home}next", redirect = true)) }
    }

    @Test
    fun aPageThatTarnReloadsIsNotTheUsersLoad() = outside { _, public ->
        val site = public.dropLast(1) + ":81/form"
        open(site)
        shown()
        main { page.setProp("levels", mapOf("public.test" to "lockdown")) }
        came("https://example.com/other")
        came(site)
        runner.waitForIdleSync()
        main { assertEquals(true, goesOn("https://127.0.0.1:1/next", redirect = true)) }
        assertEquals("local_network", refused.poll())
    }

    @Test
    fun aReloadThatWouldSendAFormAgainEnds() = outside { home, public ->
        open("${public}form")
        shown()
        send("${public}took")
        assertEquals("took" to "home", shown())
        runner.waitForIdleSync()
        answered.clear()
        main { page.command("reload", null) }
        SystemClock.sleep(1500)
        assertEquals(emptyList<String>(), answered.filter { "/took" in it })
        main { assertEquals(true, goesOn("${home}next", redirect = true)) }
        assertEquals("local_network", refused.poll())
    }

    @Test
    fun aRefusedStepBackLeavesThePageAndItsList() = outside { home, public ->
        open("${public}first")
        shown()
        open("${home}form")
        shown()
        send("${home}took")
        assertEquals("took" to "home", shown())
        open("${public}form")
        assertEquals("form" to "home", shown())
        fun list() = web(page.view())!!.copyBackForwardList().let { l -> l.currentIndex to List(l.size) { l.getItemAtIndex(it).url } }
        lateinit var before: Pair<Int, List<String>>
        main { before = list() }
        main { page.command("back", null) }
        assertEquals("local_network", refused.poll(LOADS_S, TimeUnit.SECONDS))
        SystemClock.sleep(1500)
        main {
            assertEquals(before, list())
            assertEquals("${public}form", web(page.view())!!.url)
            assertEquals(true, goesOn("${home}next", redirect = true))
        }
        assertEquals("form", named)
        assertEquals("local_network", refused.poll())
        finished.clear()
        open("${home}took")
        assertEquals("took" to "home", shown())
        assertEquals(null, refused.poll())
    }

    @Test
    fun aStepNamesThePageItBrings() = outside { home, public ->
        fun refuse(url: String, reason: String) {
            main { assertEquals(true, goesOn(url)) }
            assertEquals(reason, refused.poll())
        }
        fun list(offset: Int, url: String): Pair<String, String> {
            runner.waitForIdleSync()
            finished.clear()
            main { page.command("goToHistory", mapOf("offset" to offset, "url" to url)) }
            return shown()
        }
        for (at in listOf("${public}first", "${home}second", "${public}third")) {
            open(at)
            shown()
        }
        for (way in listOf("back", "list")) {
            refuse("${home}second", "local_network")
            assertEquals(way, "second" to "home", if (way == "back") after("back") else list(-1, "${home}second"))
            assertEquals(way, "second", named)
            main { assertEquals("$way: a page at home goes on there", false, goesOn("${home}next")) }
            main { page.command("stop", null) }
            assertEquals(way, "third" to "home", after("forward"))
        }
        assertEquals("first" to "home", list(-2, "${public}first"))
        refuse("${home}second", "local_network")
        assertEquals("second" to "home", after("forward"))
        assertEquals("second", named)
        assertEquals("first" to "home", after("back"))
        main { page.setProp("levels", mapOf("public.test" to "strict")) }
        refuse("${public}first", "https_only")
        main { page.setProp("levels", mapOf<String, String>()) }
        assertEquals("first" to "home", after("reload"))
    }

    @Test
    fun aRefusedFormEndsTheLoadItTookThePlaceOf() = outside { home, public ->
        open("${public}form")
        shown()
        main { web(page.view())!!.evaluateJavascript("document.body.innerHTML = '<form method=post action=\"${home}hit\"><button style=position:fixed;inset:0;width:100%></form>'", null) }
        SystemClock.sleep(500)
        open("${public}slow")
        until { "GET /slow" in answered }
        assertEquals("the load is under way", true, "GET /slow" in answered)
        // A page takes no touch before it is drawn first.
        assertEquals("local_network", (1..LOADS_S).firstNotNullOfOrNull {
            touch(MotionEvent.ACTION_DOWN, 600f)
            touch(MotionEvent.ACTION_UP, 600f)
            refused.poll(1, TimeUnit.SECONDS)
        })
        SystemClock.sleep(1500)
        refused.clear()
        main { assertEquals(true, goesOn("${home}next", redirect = true)) }
        assertEquals("local_network", refused.poll())
        assertEquals(true, answered.none { it.endsWith(" /hit") })
    }

    @Test
    fun aLoadTheUserAskedForOutlivesThePagesProcess() = outside { home, public ->
        open("${public}form")
        shown()
        open("${home}once")
        assertNotNull(once.poll(LOADS_S, TimeUnit.SECONDS))
        main { web(page.view())!!.let { it.webViewClient.onRenderProcessGone(it, null) } }
        assertEquals("once" to "home", after("reload"))
        assertEquals(null, refused.poll())
    }

    @Test
    fun aLoadOutlivesTheEndOfThePageBeforeIt() = outside { home, public ->
        open("${public}form")
        shown()
        main {
            page.setProp("load", mapOf("url" to "${home}slow", "seq" to ++seq))
            Handler(Looper.getMainLooper()).post { web(page.view())!!.let { it.webViewClient.onPageFinished(it, "${public}form") } }
        }
        until { "GET /slow" in answered }
        assertEquals("the load is under way", true, "GET /slow" in answered)
        runner.waitForIdleSync()
        main { assertEquals(false, goesOn("${home}next", redirect = true)) }
        assertEquals(null, refused.poll())
    }

    @Test
    fun aLoadIsAnsweredThoughThePageBeforeItEndsLate() = outside { home, public ->
        fun ends(next: String) = web(page.view())!!.let {
            it.stopLoading()
            it.webViewClient.onPageFinished(it, "${public}form")
            it.webViewClient.shouldInterceptRequest(it, asked(next))
        }
        val refusedAs = mutableMapOf<String, String?>()
        for (before in listOf("standard", "lockdown")) {
            level(before)
            open("${public}form")
            shown()
            level("standard")
            var answer: Any? = "none"
            main {
                page.setProp("load", mapOf("url" to "${home}slow", "seq" to ++seq))
                Handler(Looper.getMainLooper()).post { answer = ends("${home}slow") }
            }
            runner.waitForIdleSync()
            refusedAs["typed, $before"] = answer?.let { "$it ${refused.poll()}" }
            main { page.command("stop", null) }
            finished.clear()
        }
        /** Tells the view by hand, in this order, what WebView says of a typed load, whose request comes last. */
        fun byHand(name: String, own: List<Boolean>, later: Boolean = false, tell: (WebViewClient, WebView, (String) -> Unit) -> Unit) {
            open("${public}form")
            shown()
            val allowed = mutableListOf<Boolean>()
            var answer: Any? = "none"
            lateinit var client: WebViewClient
            main {
                val web = web(page.view())!!
                client = web.webViewClient
                web.webViewClient = WebViewClient()
                page.setProp("load", mapOf("url" to "${home}slow", "seq" to ++seq))
                val main = Handler(Looper.getMainLooper())
                fun ask(url: String) = client.shouldInterceptRequest(web, asked(url))
                main.post {
                    web.stopLoading()
                    tell(client, web) { allowed += ask(it) == null }
                    if (later) main.post { answer = ask("${home}slow") } else answer = ask("${home}slow")
                }
            }
            runner.waitForIdleSync()
            assertEquals(name, own, allowed)
            for (at in own) if (!at) assertEquals("$name: the page's own", "local_network", refused.poll())
            refusedAs[name] = answer?.let { "$it ${refused.poll()}" }
            main {
                web(page.view())!!.webViewClient = client
                page.command("stop", null)
            }
            finished.clear()
        }
        byHand("typed, the page's own ended", listOf(true)) { client, web, ask ->
            ask("${public}late")
            client.onPageFinished(web, "${public}late")
        }
        byHand("typed, the page's own refused", listOf(false)) { client, web, ask ->
            ask("${home}late")
            client.onPageStarted(web, "${home}late", null)
            client.onPageFinished(web, "${home}late")
        }
        byHand("asked", listOf(true), later = true) { client, web, ask ->
            ask("${home}slow")
            client.onPageFinished(web, "${public}form")
        }
        byHand("asked, the page's own refused", listOf(false, true), later = true) { client, web, ask ->
            ask("${home}late")
            ask("${home}slow")
            client.onPageFinished(web, "${home}late")
        }
        byHand("asked, the page before came late", listOf(true), later = true) { client, web, ask ->
            ask("${home}slow")
            client.doUpdateVisitedHistory(web, "${public}late", false)
            client.onPageFinished(web, "${public}late")
        }
        open("${public}form")
        shown()
        main {
            assertEquals(false, goesOn("${public}slow"))
            refusedAs["tapped"] = ends("${public}slow")?.toString()
        }
        open("${public}form")
        shown()
        main { assertEquals(false, goesOn("${public}form#part")) }
        came("${public}form#part")
        main { refusedAs["within the page"] = ends("${public}form#part")?.toString() }
        assertEquals(emptyMap<String, String?>(), refusedAs.filterValues { it != null })
    }

    @Test
    fun aLoadTheShellBeganOutlivesTheEndOfThePageBeforeIt() = outside { _, public ->
        open("${public}form")
        shown()
        var goesOn: Boolean? = null
        lateinit var client: WebViewClient
        main {
            val web = web(page.view())!!
            client = web.webViewClient
            web.webViewClient = WebViewClient()
            page.setProp("load", mapOf("url" to "${public}slow", "seq" to ++seq, "opener" to "${public}form"))
            val main = Handler(Looper.getMainLooper())
            main.post {
                web.stopLoading()
                client.shouldInterceptRequest(web, asked("${public}slow"))
                client.onPageFinished(web, "${public}form")
                main.post { goesOn = loading }
            }
        }
        runner.waitForIdleSync()
        assertEquals("the load is under way", true, goesOn)
        main { web(page.view())!!.webViewClient = client }
    }

    @Test
    fun aLoadLedToARefusedAddressLeadsNowhereElse() = outside { home, public ->
        open("${public}form")
        shown()
        open("${public}slow")
        until { "GET /slow" in answered }
        assertEquals("the load is under way", true, "GET /slow" in answered)
        main { assertEquals(true, goesOn("file:///next", redirect = true)) }
        assertEquals("nav_policy", refused.poll())
        main { assertEquals(true, goesOn("${home}next", redirect = true)) }
        assertEquals("local_network", refused.poll())
    }

    @Test
    fun aPageThatIsAskedForTwiceStaysThePagesWhereItLeads() = outside { home, public ->
        val error = failure()
        for (ends in listOf("fails", "ends")) {
            anew("${public}form")
            told("${home}slow") { client, web ->
                val late = asked("${public}late")
                assertEquals(null, client.shouldInterceptRequest(web, asked("${home}slow")))
                repeat(2) { assertEquals(null, client.shouldInterceptRequest(web, late)) }
                if (ends == "fails") client.onReceivedError(web, late, error) else client.onPageFinished(web, "${public}late")
                assertEquals(ends, true, client.shouldOverrideUrlLoading(web, asked("${home}next", redirect = true)))
                assertEquals(ends, "local_network", refused.poll())
                assertEquals("$ends: the user's own", null, client.shouldInterceptRequest(web, asked("${home}slow")))
                web.loadUrl("${home}slow")
                assertEquals("$ends: once it is asked for", false, client.shouldOverrideUrlLoading(web, asked("${home}next", redirect = true)))
                assertEquals(ends, null, refused.poll())
            }
            main { page.command("stop", null) }
        }
    }

    /** Opens [url] once what came before it has ended, and forgets what was refused until then. */
    private fun anew(url: String) {
        named = ""
        open(url)
        until { named == url.substringAfterLast('/') }
        refused.clear()
    }

    /** Opens [url] and tells the view by hand, in this order, what WebView would say; nothing of its own reaches the view meanwhile. Returns whether the load goes on. */
    private fun told(url: String, tell: (WebViewClient, WebView) -> Unit): Boolean {
        var done: Result<Unit>? = null
        var goesOn = false
        main {
            val web = web(page.view())!!
            val client = web.webViewClient
            web.webViewClient = WebViewClient()
            page.setProp("load", mapOf("url" to url, "seq" to ++seq))
            val main = Handler(Looper.getMainLooper())
            val end = SystemClock.uptimeMillis() + LOADS_S * 1000
            fun stopped() {
                web.stopLoading()
                // Until the stop shows in its progress, WebView says that another load goes on.
                if (web.progress < 100 && SystemClock.uptimeMillis() < end) {
                    main.post(::stopped)
                    return
                }
                done = runCatching { tell(client, web) }
                main.post {
                    goesOn = loading
                    web.webViewClient = client
                }
            }
            main.post(::stopped)
        }
        runner.waitForIdleSync()
        done!!.getOrThrow()
        return goesOn
    }

    @Test
    fun aRedirectWhileThePageLoadsTooIsNotTheUsers() = outside { home, public ->
        open("${public}form")
        shown()
        val goesOn = told("${home}slow") { client, web ->
            assertEquals(null, client.shouldInterceptRequest(web, asked("${public}late")))
            assertEquals("the user's own", null, client.shouldInterceptRequest(web, asked("${home}slow")))
            assertEquals(true, client.shouldOverrideUrlLoading(web, asked("${home}next", redirect = true)))
        }
        assertEquals("local_network", refused.poll())
        assertEquals("the user's own can still come", true, goesOn)
    }

    @Test
    fun aPageDrawnLateLeavesTheNextLoadOfItsAddressAlone() = outside { home, public ->
        for (stops in listOf(false, true)) {
            open("${public}form")
            shown()
            val goesOn = told("${public}form") { client, web ->
                repeat(2) { client.onPageCommitVisible(web, "${public}form") }
                if (stops) page.command("stop", null)
                assertEquals("stopped: $stops", stops, client.shouldInterceptRequest(web, asked("${public}form")) != null)
                if (!stops) assertEquals("the page's or the user's", true, client.shouldOverrideUrlLoading(web, asked("${home}next", redirect = true)))
            }
            assertEquals("stopped: $stops", !stops, goesOn)
            if (!stops) assertEquals("local_network", refused.poll())
            assertEquals(null, refused.poll())
            main { page.command("stop", null) }
            finished.clear()
        }
    }

    @Test
    fun aRefusedRedirectOfThePageLeavesTheUsersLoadLoading() = outside { home, public ->
        open("${public}form")
        shown()
        val goesOn = told("${home}slow") { client, web -> assertEquals(true, client.shouldOverrideUrlLoading(web, asked("${home}next", redirect = true))) }
        assertEquals("local_network", refused.poll())
        assertEquals(true, goesOn)
    }

    @Test
    fun aRefusedPageThatStartsLateLeavesTheUsersLoadAlone() = outside { home, public ->
        open("${public}form")
        shown()
        told("${home}slow") { client, web ->
            assertNotNull(client.shouldInterceptRequest(web, asked("${home}late")))
            assertEquals("local_network", refused.poll())
            assertEquals(null, client.shouldInterceptRequest(web, asked("${home}slow")))
            client.onPageStarted(web, "${home}late", null)
            web.loadUrl("${home}slow")
            assertEquals(false, client.shouldOverrideUrlLoading(web, asked("${home}next", redirect = true)))
        }
        assertEquals(null, refused.poll())
    }

    @Test
    fun aPageThatStartsAsTheUserStopsItIsStillTheirs() = outside { home, public ->
        for ((asks, starts) in listOf(listOf("slow") to "slow", listOf("slow") to "late", listOf("slow", "slow") to "slow", emptyList<String>() to "slow")) {
            anew("${public}form")
            told("${home}slow") { client, web ->
                asks.firstOrNull()?.let { assertEquals(null, client.shouldInterceptRequest(web, asked("$home$it"))) }
                page.command("stop", null)
                asks.drop(1).forEach { assertNotNull(client.shouldInterceptRequest(web, asked("$home$it"))) }
                client.onPageStarted(web, "$home$starts", null)
                assertEquals("$asks, then $starts", if (asks == listOf(starts)) null else "local_network", refused.poll())
            }
        }
    }

    @Test
    fun aStoppedPageThatStartsLateInAViewOfItsOwnLeavesThePageBeforeToCome() = atHome { home ->
        for (asksForThePageBefore in listOf(false, true)) {
            level("lockdown")
            load("one")
            assertEquals("one.html" to "one still", shown())
            var before: WebView? = null
            main { before = web(page.view()) }
            level("standard")
            open("${home}slow")
            until { "GET /slow" in answered }
            answered.clear()
            main {
                val web = web(page.view())!!
                assertFalse("a view of its own", web == before)
                page.command("stop", null)
                if (asksForThePageBefore) web.webViewClient.shouldInterceptRequest(web, asked("file://${files.getValue("one").path}"))
                web.webViewClient.onPageStarted(web, "${home}slow", null)
            }
            assertEquals("one.html" to "one still", generateSequence { shown() }.first { it.first != "slow" })
            assertEquals(null, refused.poll())
        }
    }

    @Test
    fun theUsersLoadComesThoughThePageIsLedElsewhereFirst() = outside { home, public ->
        open("${public}form")
        shown()
        told("${home}slow") { client, web ->
            assertEquals("the page's own", false, client.shouldOverrideUrlLoading(web, asked("${public}next", redirect = true)))
            assertEquals("the user's", null, client.shouldInterceptRequest(web, asked("${home}slow")))
        }
        assertEquals(null, refused.poll())
    }

    @Test
    fun aPageLedElsewhereLeadsNowhereAsTheUser() = outside { home, public ->
        open("${public}form")
        shown()
        told("${home}slow") { client, web ->
            assertEquals(false, client.shouldOverrideUrlLoading(web, asked("${public}next", redirect = true)))
            assertEquals(null, client.shouldInterceptRequest(web, asked("${public}next")))
            assertEquals(true, client.shouldOverrideUrlLoading(web, asked("${home}inside", redirect = true)))
        }
        assertEquals("local_network", refused.poll())
    }

    @Test
    fun aLoadEndsWhenItsLastRedirectIsRefused() = outside { home, public ->
        open("${public}form")
        shown()
        val own = "${public}302-held?${home}next"
        open(own)
        until { "GET /302-held?${home}next" in answered }
        main {
            val web = web(page.view())!!
            for (url in listOf("${public}late", own)) assertEquals(null, web.webViewClient.shouldInterceptRequest(web, asked(url)))
        }
        letGo.countDown()
        assertEquals("local_network", refused.poll(LOADS_S, TimeUnit.SECONDS))
        until { !marked }
        assertEquals(false, marked)
    }

    @Test
    fun aRedirectThePagesWorkerAnswersIsNotTheUsers() = atHome { home ->
        val profiles = ProfileStore.getInstance()
        val workers = { client: ServiceWorkerClient? -> main { for (name in profiles.allProfileNames) profiles.getProfile(name)!!.serviceWorkerController.setServiceWorkerClient(client) } }
        // A worker needs a secure page, here one of this device, whose workers Tarn refuses.
        workers(null)
        try {
            open("${home}worker")
            var ready = false
            until { main { ready = web(page.view())!!.title == "held" }; ready }
            assertEquals("the worker holds the page", true, ready)
            open("${home}slow")
            until { "GET /slow" in answered }
            assertEquals("local_network", (1..LOADS_S).firstNotNullOfOrNull {
                touch(MotionEvent.ACTION_DOWN, 600f)
                touch(MotionEvent.ACTION_UP, 600f)
                refused.poll(1, TimeUnit.SECONDS) ?: "GET /next".takeIf { it in answered }
            })
            assertEquals(true, answered.none { it.endsWith(" /next") })
        } finally {
            workers(TarnApp.SERVICE_WORKERS)
        }
    }

    @Test
    fun anAddressLeadsHomeOverAnotherPage() = outside { home, public ->
        open("${public}form")
        shown()
        open("${public}302?${public}302?${home}next")
        until { named == "next" }
        assertEquals("next" to null, named to refused.poll())
    }

    @Test
    fun aHomePageAskedForAgainLeadsOn() {
        for (way in listOf("reload", "typed")) atHome { home ->
            named = ""
            open("${home}turns?${home}next")
            shown()
            if (way == "reload") main { page.command("reload", null) } else open("${home}turns?${home}next")
            until { named == "next" }
            assertEquals(way, "next" to null, named to refused.poll())
        }
    }

    @Test
    fun aPageThatLeadsHomeWhenItComesAgainIsOffered() {
        for (way in listOf("reload", "typed", "back", "forward")) outside { home, public ->
            answered.clear()
            val stage = main { PageStage(activity).also { activity.findViewById<FrameLayout>(android.R.id.content).addView(it) } }
            lateinit var pages: Pages
            val core = main {
                Core(Shelled, object : Platform {
                    override fun changed(parts: JSONObject) = Unit
                    override fun views(views: JSONArray) = pages.show(views)
                    override fun effect(effect: JSONObject) {
                        if (effect.getString("do") == "command") pages.command(effect.getString("view"), effect.getString("name"), effect.opt("args"))
                    }
                }).also {
                    pages = Pages(stage, false, it)
                    it.take(JSONObject(Shell.open(Shell.owner())!!))
                }
            }
            fun state(part: String) = main { core.call("wake"); core.part(part).value }
            fun shows() = state("page").run { optString("url") to optBoolean("loading") }
            fun came(url: String) = until { shows() == url to false }.also { assertEquals(way, url to false, shows()) }
            fun go(url: String) = main { core.call("open", "text" to url, "new" to false) }.also { came(url) }
            val turns = "${public}turns?${home}next"
            val tab = main { core.call("open", "text" to "${public}form", "new" to true); core.part("tabs").value.getString("active") }
            try {
                came("${public}form")
                go(turns)
                when (way) {
                    "reload" -> main { core.call("reload") }
                    "typed" -> main { core.call("open", "text" to turns) }
                    "back" -> { go("${public}other"); main { core.call("pageBack") } }
                    else -> { main { core.call("pageBack") }; came("${public}form"); main { core.call("forward") } }
                }
                fun offer() = state("prompts").optJSONObject("notice")?.getJSONArray("actions")?.optJSONObject(0)
                until { offer() != null }
                assertEquals(way, "Open Anyway", offer()?.getString("label"))
                SystemClock.sleep(offer()!!.getLong("waits") + 500)
                assertEquals("$way: still there", "Open Anyway", offer()?.getString("label"))
                assertEquals(way, true, answered.none { it.endsWith(" /next") })
                val call = offer()!!.getJSONObject("call")
                main { core.call(call) }
                came("${home}next")
            } finally {
                main {
                    core.call("close", "tab" to tab)
                    pages.destroy()
                    (stage.parent as FrameLayout).removeView(stage)
                }
            }
        }
    }

    @Test
    fun aPageRefusedBeforeTheUsersLoadIsNoVisit() = outside { home, public ->
        open("${public}form")
        shown()
        main { assertNotNull(web(page.view())!!.let { it.webViewClient.shouldInterceptRequest(it, asked("${home}late")) }) }
        assertEquals("local_network", refused.poll(LOADS_S, TimeUnit.SECONDS))
        told("${home}slow") { client, web ->
            assertEquals(null, client.shouldInterceptRequest(web, asked("${home}slow")))
            client.onPageStarted(web, "${home}late", null)
            client.doUpdateVisitedHistory(web, "${home}late", false)
            client.onPageCommitVisible(web, "${home}late")
            client.onPageStarted(web, "${home}slow", null)
            client.doUpdateVisitedHistory(web, "${home}slow", false)
        }
        assertEquals(listOf("${public}form", "${home}slow"), shownUrls)
    }

    @Test
    fun aStepBackThatIsStoppedLeavesNoOtherStepBack() = atHome { home ->
        val gone = "http://127.0.0.1:${ServerSocket(0).use { it.localPort }}/"
        open("${home}moves?${home}slow")
        shown()
        open("${home}slow")
        until { "GET /slow" in answered }
        main { web(page.view())!!.let { it.webViewClient.onRenderProcessGone(it, null) } }
        runner.waitForIdleSync()
        open(gone)
        until { named.isEmpty() && stepsBack }
        assertEquals("a way back", true, stepsBack)
        answered.clear()
        main { page.command("back", null) }
        until { "GET /slow" in answered }
        main { page.command("stop", null) }
        until(5_000) { !stepsBack }
        assertEquals(false, stepsBack)
    }

    @Test
    fun aPageThatMovedAwayIsNoStepBackFromTheErrorPageItLedTo() = atHome { home ->
        val gone = "http://127.0.0.1:${ServerSocket(0).use { it.localPort }}/"
        open("${home}moves?${gone}moved")
        shown()
        open("${home}slow")
        until { "GET /slow" in answered }
        main { web(page.view())!!.let { it.webViewClient.onRenderProcessGone(it, null) } }
        runner.waitForIdleSync()
        open(gone)
        until { named.isEmpty() && goesBack }
        assertEquals("a way back", "" to true, named to goesBack)
        main { page.command("back", null) }
        until { named == "moved" }
        SystemClock.sleep(500)
        assertEquals("moved" to false, named to goesBack)
    }

    /** What WebView says of a server that is not there. */
    private fun failure(): WebResourceError {
        val errors = LinkedBlockingQueue<WebResourceError>()
        val web = main { WebView(activity) }
        main {
            web.webViewClient = object : WebViewClient() {
                override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
                    errors += error
                }
            }
            web.loadUrl("http://127.0.0.1:${ServerSocket(0).use { it.localPort }}/")
        }
        return errors.poll(LOADS_S, TimeUnit.SECONDS).also { main { web.destroy() } }!!
    }

    @Test
    fun aRedirectMovedToHttpsStaysStopped() = outside { _, public ->
        level("strict")
        open("https://public.test/slow")
        runner.waitForIdleSync()
        main {
            val web = web(page.view())!!
            assertEquals(true, goesOn("http://other.test/slow", redirect = true))
            page.command("stop", null)
            assertNotNull(web.webViewClient.shouldInterceptRequest(web, asked("https://other.test/slow")))
        }
        assertEquals(public, null, refused.poll())
    }

    @Test
    fun aPageAtLockdownIsOneStepBackFromAnErrorPage() = atHome { home ->
        val gone = "http://127.0.0.1:${ServerSocket(0).use { it.localPort }}/"
        for (stops in listOf(false, true)) {
            level("lockdown")
            load("one")
            assertEquals("one.html" to "one still", shown())
            level("standard")
            open(gone)
            until { named.isEmpty() && goesBack }
            assertEquals("a way back", "" to true, named to goesBack)
            if (stops) {
                open("${home}slow")
                runner.waitForIdleSync()
                main { page.command("stop", null) }
            }
            finished.clear()
            main { page.command("back", null) }
            var shows: String? = null
            until {
                main { shows = web(page.view())!!.let { "${it.title} ${it.canGoBack()}" } }
                shows == "one still false" && !goesBack
            }
            assertEquals("$stops", "one still false" to false, shows to goesBack)
            finished.clear()
        }
    }

    @Test
    fun aPageThatIsGoneTooIsNoStepBackFromItsOwnErrorPage() {
        level("lockdown")
        load("one")
        shown()
        level("standard")
        open("http://127.0.0.1:${ServerSocket(0).use { it.localPort }}/")
        until { named.isEmpty() && goesBack }
        assertEquals("a way back", "" to true, named to goesBack)
        assertEquals("the page is gone", true, files.getValue("one").delete())
        main { page.command("back", null) }
        until { named == "one.html" && !goesBack }
        assertEquals("one.html" to false, named to goesBack)
    }

    @Test
    fun aLoadGoesOnWhenAWarningBeforeItIsLeft() = outside { home, public ->
        open("${public}form")
        shown()
        open("${home}slow")
        until { "GET /slow" in answered }
        main {
            page.command("pageBefore", null)
            assertEquals(false, goesOn("${home}next", redirect = true))
        }
        assertEquals(null, refused.poll())
    }

    @Test
    fun theUsersLoadComesWhenTheOneBeforeIsAskedAboutLate() = outside { home, public ->
        fun ask(url: String, method: String = "GET"): Any? {
            var answer: Any? = null
            main { answer = web(page.view())!!.let { it.webViewClient.shouldInterceptRequest(it, asked(url, method = method)) } }
            return answer
        }
        fun begin(vararg urls: String) = urls.forEach {
            open(it)
            runner.waitForIdleSync()
        }
        /** What WebView still asks of the loads before is over once the page came. */
        fun anew() {
            var shows: String? = null
            finished.clear()
            open("${public}form")
            until {
                shows = finished.poll()?.first ?: shows
                shows == "form"
            }
            assertEquals("the form is on screen", "form", shows)
            refused.clear()
        }
        open("${public}form")
        shown()
        for (order in listOf(listOf(public, home), listOf(public, home, public, home))) {
            begin("${public}slow", "${home}slow")
            for (at in order) assertEquals("$order", null, ask("${at}slow"))
            main { assertEquals("$order", false, goesOn("${home}next", redirect = true)) }
            assertEquals("$order", null, refused.poll())
        }

        anew()
        begin("${public}slow", "${home}slow")
        assertEquals(null, ask("${public}slow"))
        main { assertEquals("the page's own", true, goesOn("${home}next")) }
        assertEquals("local_network", refused.poll())
        assertEquals("a form", null, ask("${public}took", "POST"))
        main { assertEquals("where it leads", true, goesOn("${home}next", redirect = true)) }
        assertEquals("local_network", refused.poll())
        assertNotNull("after it", ask("${home}slow"))
        assertEquals("local_network", refused.poll())
        anew()
        begin("${home}slow", "${public}slow")
        main { page.command("stop", null) }
        runner.waitForIdleSync()
        assertNotNull("once it ended", ask("${home}slow"))
        assertEquals("local_network", refused.poll())
        anew()
        begin("${home}slow?first", "${public}slow", "http://other.test/slow")
        assertNotNull(ask("${home}slow?first"))
        assertEquals("the first of three", null, refused.poll())
    }

    @Test
    fun theUsersPageComesAlsoWhenItComesLate() = outside { home, public ->
        fun ask(url: String, method: String = "GET") = web(page.view())!!.let { it.webViewClient.shouldInterceptRequest(it, asked(url, method = method)) }
        fun starts(url: String) = web(page.view())!!.let { it.webViewClient.onPageStarted(it, url, null) }
        fun begin(vararg urls: String) = urls.forEach {
            answered.clear()
            open(it)
            until { "GET /slow" in answered }
        }
        open("${public}form")
        shown()

        begin("${public}slow", "${home}slow")
        main {
            ask("${home}slow")
            ask("${public}slow")
            starts("${home}slow")
        }
        assertEquals("the load before is asked about last", null, refused.poll())

        begin("${home}slow", "${public}slow")
        main {
            assertNotNull(ask("${home}slow"))
            starts("${home}slow")
            page.command("stop", null)
        }
        assertEquals("the next one has begun", null, refused.poll())

        begin("${home}slow", "${public}slow")
        main {
            ask("${public}took", "POST")
            starts("${home}slow")
        }
        assertEquals("a form took their place", "local_network", refused.poll())
        assertEquals(null, refused.poll())
    }

    @Test
    fun aRequestAfterStopStaysUnanswered() = outside { home, public ->
        open("${public}form")
        shown()
        repeat(30) {
            main {
                page.setProp("load", mapOf("url" to "${home}slow", "seq" to ++seq))
                page.command("stop", null)
            }
            SystemClock.sleep(100)
            assertEquals("$it", null, refused.poll())
        }
        main { web(page.view())!!.let { assertNotNull(it.webViewClient.shouldInterceptRequest(it, asked("${home}next"))) } }
        runner.waitForIdleSync()
        assertEquals("the page's own", "local_network", refused.poll())
    }

    @Test
    fun aFileTheUserOpensIsSaved() = outside { home, public ->
        for (before in listOf(null, "${public}form", "${home}form")) {
            if (before != null) {
                open(before)
                shown()
            }
            open("${home}file")
            val saved = downloads.poll(LOADS_S, TimeUnit.SECONDS)!!
            assertEquals("$before: ${saved["message"]}", "finished", saved["state"])
            assertEquals("home", File(saved["path"].toString()).run { readText().also { delete() } }.substringAfterLast('>'))
            finished.clear()
        }
        open("${public}form")
        shown()
        main { web(page.view())!!.evaluateJavascript("location.href = '${home}file'", null) }
        assertEquals("local_network", refused.poll(LOADS_S, TimeUnit.SECONDS))
        assertEquals(null, downloads.poll())
    }

    @Test
    fun aFileTheUserOpensIsSavedThoughThePageAsksInBetween() = outside { home, public ->
        open("${public}form")
        shown()
        open("${home}file-later")
        until { "GET /file-later" in answered }
        main { assertEquals(null, web(page.view())!!.let { it.webViewClient.shouldInterceptRequest(it, asked("${public}late")) }) }
        val saved = downloads.poll(LOADS_S, TimeUnit.SECONDS)!!
        assertEquals("${saved["message"]}", "finished", saved["state"])
        File(saved["path"].toString()).delete()
        assertEquals(null, refused.poll())
    }

    @Test
    fun aDownloadOutlivesTheStoreItsPageHad() = atHome { home ->
        open("${home}file-held")
        val id = saving.poll(LOADS_S, TimeUnit.SECONDS)!!
        main { Stores.release(activity, "0123456789abcdef0123456789abcdef") }
        assertNotNull(main { Downloads.find(id) })
        letGo.countDown()
        val saved = downloads.poll(LOADS_S, TimeUnit.SECONDS)!!
        assertEquals("${saved["message"]}", listOf(id, "finished"), listOf(saved["id"], saved["state"]))
        File(saved["path"].toString()).delete()
    }

    @Test
    fun theShellEndsADownloadWithoutAWord() = atHome { home ->
        open("${home}file-held")
        val id = saving.poll(LOADS_S, TimeUnit.SECONDS)!!
        Host.endDownload(id)
        runner.waitForIdleSync()
        assertEquals(null, main { Downloads.find(id) })
        letGo.countDown()
        assertEquals(null, downloads.poll(1, TimeUnit.SECONDS))
    }

    @Test
    fun aPageAtLockdownIsBackWhenTheNextLoadBringsNone() = atHome { home ->
        main { page.setProp("levels", mapOf("public.test" to "strict")) }
        val showed = mutableMapOf<String, String?>()
        for (way in listOf("stop", "none", "file", "302?http://public.test/", "crash", "certificate")) {
            level("lockdown")
            load("one")
            assertEquals("one.html" to "one still", shown())
            var before: WebView? = null
            main { before = web(page.view()) }
            level("standard")
            answered.clear()
            val silent = if (way == "certificate") untrusted() else null
            open(if (silent != null) "https://127.0.0.1:${silent.localPort}/" else "$home${if (way in listOf("stop", "crash")) "slow" else way}")
            if (way == "stop") runner.waitForIdleSync()
            if (way == "crash") {
                until { "GET /slow" in answered }
                answered.clear()
                main { web(page.view())!!.let { it.webViewClient.onRenderProcessGone(it, null) } }
                runner.waitForIdleSync()
                main { page.command("reload", null) }
                until { "GET /slow" in answered }
            }
            if (silent != null) {
                assertNotNull("no question about the certificate", untrusted.poll(LOADS_S, TimeUnit.SECONDS))
                SystemClock.sleep(500)
                main { assertEquals("the question stays", "", web(page.view())!!.title) }
                silent.close()
            }
            if (way in listOf("stop", "crash", "certificate")) main { page.command(if (way == "certificate") "pageBefore" else "stop", null) }
            var shows: String? = null
            until {
                main { shows = web(page.view())!!.let { "${it.title} ${it.canGoBack()} ${it === before}" } }
                shows == "one still false false"
            }
            showed[way] = "$shows${if (emptied.poll(if (way == "file") 1 else 0, TimeUnit.SECONDS) == true) ", only downloaded" else ""}"
            assertEquals(way, if (way.startsWith("302")) "https_only" else null, refused.poll())
            finished.clear()
        }
        downloads.poll(LOADS_S, TimeUnit.SECONDS)!!["path"]?.let { File(it.toString()).delete() }
        assertEquals("the page, no way back, another view", emptyMap<String, String?>(), showed.filterValues { it != "one still false false" })
    }

    /** A server whose certificate nobody vouches for. */
    private fun untrusted(): ServerSocket {
        val keys = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore").run {
            initialize(KeyGenParameterSpec.Builder("test", KeyProperties.PURPOSE_SIGN).setDigests(KeyProperties.DIGEST_NONE, KeyProperties.DIGEST_SHA256).build())
            generateKeyPair()
        }
        val managers = KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm()).apply { init(keys, null) }.keyManagers
        val server = SSLContext.getInstance("TLS").apply { init(managers, null, null) }.serverSocketFactory.createServerSocket(0, 9, InetAddress.getByName("127.0.0.1"))
        thread {
            try {
                while (true) server.accept().let { asked -> thread { runCatching { (asked as SSLSocket).use { it.startHandshake() } } } }
            } catch (_: SocketException) {
                keys.deleteEntry("test")
            }
        }
        return server
    }

    @Test
    fun aFieldAboveThePageKeepsTheKeyboard() = atHome { home ->
        val keyboard = activity.getSystemService(InputMethodManager::class.java)
        lateinit var field: EditText
        var lost = 0
        main {
            field = EditText(activity)
            field.setOnFocusChangeListener { _, has -> if (!has) lost++ }
            activity.findViewById<FrameLayout>(android.R.id.content).addView(field)
        }
        try {
            for (path in listOf("restless", "eager")) {
                open("$home$path")
                if (path == "restless") {
                    shown()
                    touch(MotionEvent.ACTION_DOWN, 900f)
                    touch(MotionEvent.ACTION_UP, 900f)
                    SystemClock.sleep(500)
                    main { assertEquals("a touch gives the page the keyboard", true, web(page.view())!!.isFocused) }
                }
                main {
                    field.text.clear()
                    field.requestFocus()
                    keyboard.showSoftInput(field, 0)
                    lost = 0
                }
                until {
                    var takes = false
                    main { takes = keyboard.isActive(field) }
                    takes
                }
                for (letter in "abcdefghijklmnopqrstuvwxyz") {
                    runner.sendStringSync("$letter")
                    SystemClock.sleep(100)
                    main { assertEquals("$path $letter", true, keyboard.isActive(field)) }
                }
                if (path == "eager") shown()
                runner.sendStringSync("0")
                runner.waitForIdleSync()
                until(KEY_MS) {
                    var came = false
                    main { came = field.text.endsWith("0") }
                    came
                }
                main { assertEquals("$path", "abcdefghijklmnopqrstuvwxyz0" to 0, field.text.toString() to lost) }
                val typed = LinkedBlockingQueue<String>()
                main { web(page.view())!!.evaluateJavascript("typed + '|' + field.value") { typed += it } }
                assertEquals(path, "\"0|\"", typed.poll(LOADS_S, TimeUnit.SECONDS))
            }
        } finally {
            main { (field.parent as FrameLayout).removeView(field) }
        }
    }

    @Test
    fun aWindowKnowsThePageThatOpenedIt() = atHome { home ->
        load("one")
        shown()
        lateinit var window: WebView
        main {
            val web = web(page.view())!!
            val transport = web.WebViewTransport()
            web.webChromeClient!!.onCreateWindow(web, false, true, Handler(Looper.getMainLooper()) { true }.obtainMessage(0, transport))
            window = transport.webView!!
        }
        open(home)
        shown()
        main { window.webViewClient.onPageStarted(window, "${home}next", null) }
        assertEquals("shield", refused.poll(LOADS_S, TimeUnit.SECONDS))
        assertEquals(emptyList<String>(), popups.toList())
    }

    /** A server in the user's own network; it never answers for "slow", nor the first time for "once". */
    private fun atHome(work: (String) -> Unit) = ServerSocket(0, 9, InetAddress.getByName("127.0.0.1")).use { device ->
        val held = CopyOnWriteArrayList<Socket>()
        val first = AtomicBoolean(true)
        thread {
            try {
                while (true) device.accept().let { asked ->
                    held += asked
                    thread { runCatching { answer(asked, first) } }
                }
            } catch (_: SocketException) {
                held.forEach(Socket::close)
            }
        }
        level("standard")
        work("http://127.0.0.1:${device.localPort}/")
    }

    private val counts = "<title>home</title><input id=field autofocus style=width:100%;height:100%><script>let typed = 0; for (const e of ['keydown', 'beforeinput', 'input']) addEventListener(e, () => typed++, true); field.focus(); focus()"
    private val letGo = CountDownLatch(1)
    private val worker = "<title>worker</title><form method=post action=/led><button style=position:fixed;inset:0;width:100%></form><script>navigator.serviceWorker.oncontrollerchange = () => document.title = 'held'; navigator.serviceWorker.register('/sw.js')</script>"
    private val answers = "oninstall = () => skipWaiting(); onactivate = e => e.waitUntil(clients.claim()); onfetch = e => { if (e.request.url.endsWith('/led')) e.respondWith(Response.redirect('/next')) }"
    private val pages = mapOf("/worker" to worker, "/sw.js" to answers, "/none" to "", "/held" to "", "/eager" to "$counts</script>", "/restless" to "$counts; setInterval(() => { field.blur(); field.focus(); focus() }, 100)</script>")

    /** WebView also opens connections it asks nothing on, so each has its own thread. */
    private fun answer(asked: Socket, first: AtomicBoolean) {
        val bytes = ByteArray(8192)
        val request = String(bytes, 0, asked.getInputStream().read(bytes).coerceAtLeast(0))
        if (request.isEmpty()) return asked.close()
        val path = request.substringAfter(' ').substringBefore(' ')
            .let { if (it.startsWith("http:")) "/" + it.substringAfter("//").substringAfter('/') else it }
        answered += request.substringBefore(' ') + " " + path
        val status = when (path.substringBefore('?')) {
            "/302", "/307", "/308" -> "${path.substring(1, 4)} Moved\r\nLocation: ${path.substringAfter('?')}"
            "/none", "/held" -> "204 No Content"
            "/file", "/file-later", "/file-held" -> "200 OK\r\nContent-Disposition: attachment; filename=opened.txt"
            "/sent" -> "307 Temporary Redirect\r\nLocation: /took"
            "/302-held" -> "302 Moved\r\nLocation: ${path.substringAfter('?')}"
            "/turns" -> "${if (first.getAndSet(false)) "200 OK" else "302 Moved\r\nLocation: ${path.substringAfter('?')}"}\r\nCache-Control: no-store"
            "/moves" -> if (first.getAndSet(false)) "200 OK" else "302 Moved\r\nLocation: ${path.substringAfter('?')}"
            "/locked" -> "401 Unauthorized\r\nWWW-Authenticate: Basic realm=home"
            else -> "200 OK"
        }
        if (path == "/none" || path == "/file-later") SystemClock.sleep(1000)
        if (path == "/held" || path == "/file-held" && !first.getAndSet(false) || path.startsWith("/302-held?")) letGo.await(LOADS_S, TimeUnit.SECONDS)
        if (path == "/eager") SystemClock.sleep(2000)
        if (path == "/once" && first.getAndSet(false)) once += true
        else if (path.substringBefore('?') != "/slow" && !path.endsWith(":81")) asked.use { it.getOutputStream().write("HTTP/1.1 $status\r\nContent-Type: text/${if (path == "/sw.js") "javascript" else "html"}\r\nConnection: close\r\n\r\n${pages[path] ?: "<title>home</title>home"}".toByteArray()) }
    }

    /** The pages of `.test` names come from the same server, through a proxy only this test sets. */
    private fun outside(work: (String, String) -> Unit) = atHome { home ->
        val proxy = ProxyController.getInstance()
        fun wait(change: (Runnable) -> Unit) = CountDownLatch(1).let { done ->
            change { done.countDown() }
            assertEquals(true, done.await(LOADS_S, TimeUnit.SECONDS))
        }
        wait { proxy.setProxyOverride(ProxyConfig.Builder().addProxyRule(home.dropLast(1)).build(), Runnable::run, it) }
        try {
            work(home, "http://public.test/")
        } finally {
            wait { proxy.clearProxyOverride(Runnable::run, it) }
        }
    }

    private fun send(to: String) {
        finished.clear()
        main { web(page.view())!!.evaluateJavascript("document.body.innerHTML = '<form method=post action=\"$to\"><input name=a value=b></form>'; document.forms[0].submit()", null) }
    }

    /** The page itself starts a load, which the engine only lets it do after a touch while another load is under way. */
    private fun goesOn(url: String, redirect: Boolean = false) = web(page.view())!!.let { it.webViewClient.shouldOverrideUrlLoading(it, asked(url, redirect)) }

    private fun asked(url: String, redirect: Boolean = false, mainFrame: Boolean = true, method: String = "GET") = object : WebResourceRequest {
        override fun getUrl() = Uri.parse(url)
        override fun isForMainFrame() = mainFrame
        override fun isRedirect() = redirect
        override fun hasGesture() = true
        override fun getMethod() = method
        override fun getRequestHeaders() = mapOf("Accept" to "image/*")
    }

    private fun came(url: String) {
        runner.waitForIdleSync()
        main { web(page.view())!!.let { it.webViewClient.doUpdateVisitedHistory(it, url, false) } }
    }

    private fun drawn(url: String) = main { web(page.view())!!.let { it.webViewClient.onPageCommitVisible(it, url) } }

    private var began = 0L

    private fun touch(action: Int, y: Float, slid: Float = 0f) {
        if (action == MotionEvent.ACTION_DOWN) began = SystemClock.uptimeMillis()
        val event = MotionEvent.obtain(began, SystemClock.uptimeMillis(), action, 300f, y, 0).apply {
            source = InputDevice.SOURCE_TOUCHSCREEN
            offsetLocation(0f, slid)
        }
        main { page.view().dispatchTouchEvent(event) }
        event.recycle()
        SystemClock.sleep(16)
    }

    private fun drag(from: Float, by: Float, slides: Float = 0f): Boolean? {
        touch(MotionEvent.ACTION_DOWN, from)
        for (at in 1..20) touch(MotionEvent.ACTION_MOVE, from + at * by, at * slides)
        touch(MotionEvent.ACTION_UP, from + 20 * by, 20 * slides)
        return ends.poll(1, TimeUnit.SECONDS)
    }

    private fun web(view: View): WebView? = view as? WebView ?: (view as? ViewGroup)?.children?.firstNotNullOfOrNull(::web)

    private var seq = 0

    private fun open(url: String, opener: String? = null, anyway: Boolean = false) = main { page.setProp("load", mapOf("url" to url, "seq" to ++seq, "opener" to opener, "anyway" to anyway)) }

    private fun load(name: String, part: String = "") = main { page.setProp("load", mapOf("url" to "file://${files.getValue(name).path}$part", "seq" to ++seq, "file" to true)) }

    private fun level(name: String) = main { page.setProp("level", name) }

    private fun after(command: String): Pair<String, String> {
        runner.waitForIdleSync()
        finished.clear()
        main { page.command(command, null) }
        return shown()
    }

    private fun shown(): Pair<String, String> = finished.poll(LOADS_S, TimeUnit.SECONDS).also { assertNotNull("no page finished", it) }!!

    private fun until(ms: Long = LOADS_S * 1000, come: () -> Boolean) {
        val end = SystemClock.uptimeMillis() + ms
        while (!come() && SystemClock.uptimeMillis() < end) SystemClock.sleep(10)
    }

    private fun <T> main(work: () -> T): T {
        var done: Result<T>? = null
        runner.runOnMainSync { done = runCatching(work) }
        return done!!.getOrThrow()
    }
}
