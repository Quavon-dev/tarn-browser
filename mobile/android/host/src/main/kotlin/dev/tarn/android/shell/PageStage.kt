// SPDX-FileCopyrightText: The Tarn contributors
// SPDX-License-Identifier: GPL-3.0-or-later

package dev.tarn.android.shell

import android.annotation.TargetApi
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Outline
import android.graphics.RenderEffect
import android.graphics.RenderNode
import android.graphics.Shader
import android.os.Build
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewOutlineProvider
import android.view.WindowInsets
import android.widget.FrameLayout
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.IntSize
import androidx.core.graphics.Insets
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsCompat.Type
import androidx.core.view.children
import androidx.core.view.isVisible

/**
 * Holds what lies behind the chrome: the web views, the start page above them and the sheets that
 * show a page of their own on top. All of it is drawn once into [node], which the screen and
 * every glass share: a WebView drawn again for each glass leaves parts of the page blank.
 */
class PageStage(context: Context) : FrameLayout(context) {
    val pages = FrameLayout(context)
    val start = FrameLayout(context)
    internal val sheets = FrameLayout(context)
    val node: RenderNode? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) RenderNode("pages").apply { setUseCompositingLayer(true, null) } else null

    /** Called when something in the stage draws anew. */
    var onRedraw: (() -> Unit)? = null

    /** How much of the bottom the bar hides, in pixels. */
    var covered: Int
        get() = hidden
        set(value) {
            if (hidden == value) return
            hidden = value
            requestApplyInsets()
        }
    private var hidden by mutableIntStateOf(0)

    /** How much of the start side the sidebar hides and how much of the top a toolbar does, in pixels. */
    var beside by mutableIntStateOf(0)
        private set
    var above by mutableIntStateOf(0)
        private set
    private var goesOn = false

    /** Where the pages lie, which a split shares among its panes. */
    internal var room by mutableStateOf(Rect.Zero)
        private set

    /** See every touch and every move of a pointer over the stage before the pages do. */
    val watchers = LinkedHashSet<(MotionEvent) -> Unit>()

    /** What lies around the pages. */
    internal var frame by mutableStateOf(FRAME)
        private set

    internal fun framed(by: Frame) {
        if (by == frame) return
        frame = by
        requestApplyInsets()
        onPageSize?.invoke()
    }

    private val page = node?.let { RenderNode("page").apply { setUseCompositingLayer(true, null) } }
    private val strip = node?.let { RenderNode("beside") }
    private val soft = SOFT * resources.displayMetrics.density

    /** Whether the page runs on beneath the bar, which it then learns as its safe area, or ends above it. */
    var beneath = false
        set(value) {
            if (field == value) return
            field = value
            requestApplyInsets()
        }

    /** Whether the bar lies over the page now: not beside a split's panes nor while the page ends above the keyboard. */
    internal var overlaps by mutableStateOf(false)
        private set

    /** Whether the keyboard on screen is for a field of the chrome, which leaves the page as it is. */
    var aside = false
        set(value) {
            if (field == value) return
            field = value
            requestApplyInsets()
        }

    /** The same while a field of the assistant has the focus. */
    var asking = false
        set(value) {
            if (field == value) return
            field = value
            requestApplyInsets()
        }

    /**
     * Lays the page out beside and below what covers it; with [glides] it moves there. Where the
     * sidebar is glass the page's edge [goesOn] beneath it, mirrored and blurred, else the stage's
     * own fill shows there.
     */
    fun cover(beside: Int, above: Int, goesOn: Boolean, glides: Boolean) {
        if (beside == this.beside && above == this.above && goesOn == this.goesOn) return
        val by = (this.beside - beside) * if (layoutDirection == LAYOUT_DIRECTION_LTR) 1 else -1
        this.beside = beside
        this.above = above
        this.goesOn = goesOn
        requestApplyInsets()
        invalidate()
        if (by == 0) return
        pages.animate().cancel()
        pages.translationX = if (glides) by.toFloat() else 0f
        if (glides) pages.animate().translationX(0f).setDuration(GLIDE_MS).setUpdateListener { invalidate() }
    }

    /** The pages Tarn draws something of its own over, by their view's name: a screen reader finds only what is drawn. */
    var replaced = emptySet<String>()
        set(value) {
            if (field == value) return
            field = value
            pages.children.forEach(::tell)
        }

    /** Tells a screen reader whether the page in [holder] may be reached; one without a name is nobody's to reach. */
    fun tell(holder: View) {
        (holder.tag as? String)?.let { holder.hide(it in replaced) }
    }

    /** Where a finger last came down on the page. */
    internal var finger = Offset.Zero
        private set

    init {
        for (layer in listOf(pages, start, sheets)) addView(layer, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.MATCH_PARENT))
        // Beside a sheet the page beneath takes no touch; the sheet's own page gets those on it.
        // An extension's background page waits here too, unseen.
        sheets.setOnTouchListener { _, _ -> sheets.children.any(View::isVisible) }
        sheets.setOnHierarchyChangeListener(object : OnHierarchyChangeListener {
            override fun onChildViewAdded(parent: View, child: View) = lay(child)

            override fun onChildViewRemoved(parent: View, child: View) = Unit
        })
    }

    /** The share of [room] the pane in front of a split has. */
    internal var front: List<Float>? = null

    /** Where the page of a split's pane at [place] lies in [room], beneath its name. */
    internal fun page(place: List<Float>, room: Rect = this.room): Rect {
        val density = resources.displayMetrics.density
        return pane(place, room, frame.panes * density).run { copy(top = minOf(top + frame.name * density, bottom)) }
    }

    /** The room the open page has: the pane in front of a split, else all of it. */
    private fun share() = front?.let { page(it) } ?: room

    /** Where the open page is drawn on the stage, in pixels. */
    internal fun placed() = if (front == null) pageSize?.takeIf { !room.isEmpty }?.let(::fitted) ?: room else share()

    /** A page of [size] in dp, scaled down to the room it has and in its middle. */
    internal fun fitted(size: IntSize): Rect {
        val high = if (beneath) room.height - covered else room.height
        val full = Size(size.width.toFloat(), size.height.toFloat()) * resources.displayMetrics.density
        val drawn = full * minOf(1f, room.width / full.width, high / full.height)
        return Rect(room.topLeft + Offset((room.width - drawn.width) / 2, (high - drawn.height) / 2), drawn)
    }

    /** The size of the open page's room in dp of [density], or null before there is one. */
    fun room(density: Float) = share().run { width / density to height / density }.takeIf { (wide, high) -> wide > 0 && high > 0 }

    /** The size the open page is laid out at and scaled down from, in dp, or null for the room it has. */
    var pageSize: IntSize? = null
        set(value) {
            if (field == value) return
            field = value
            onPageSize?.invoke()
        }
    internal var onPageSize: (() -> Unit)? = null

    private var margin = 0
    private var sheet: IntSize? = null

    /** Lays the pages over the tab's own out as cards of [size] in pixels, or as large as fits with [margin] around. */
    fun sized(margin: Int, size: IntSize?) {
        if (margin == this.margin && size == sheet) return
        this.margin = margin
        sheet = size
        for (at in 0 until sheets.childCount) lay(sheets.getChildAt(at))
        requestApplyInsets()
    }

    private fun lay(card: View) {
        card.layoutParams = LayoutParams(sheet?.width ?: LayoutParams.MATCH_PARENT, sheet?.height ?: LayoutParams.MATCH_PARENT, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL)
        card.clipToOutline = true
        card.outlineProvider = object : ViewOutlineProvider() {
            override fun getOutline(view: View, outline: Outline) = outline.setRoundRect(0, 0, view.width, view.height, CARD * resources.displayMetrics.density)
        }
    }

    /** Lets those cards rise from [far] below their place, over a page that darkens. */
    fun raise(progress: Float, far: Float) {
        sheets.setBackgroundColor(Color.argb((SHADE * progress.coerceIn(0f, 1f)).toInt(), 0, 0, 0))
        for (at in 0 until sheets.childCount) sheets.getChildAt(at).run {
            alpha = progress.coerceIn(0f, 1f)
            translationY = (1f - progress) * far
        }
    }

    fun lower() {
        sheets.background = null
        sized(0, null)
    }

    override fun dispatchApplyWindowInsets(insets: WindowInsets): WindowInsets {
        val all = WindowInsetsCompat.toWindowInsetsCompat(insets, this)
        val bars = all.getInsets(Type.systemBars() or Type.displayCutout())
        val keyboard = if (aside || asking) 0 else all.getInsets(Type.ime()).bottom
        val bottom = maxOf(bars.bottom, covered)
        val around = (frame.page * resources.displayMetrics.density).toInt()
        val under = if (beneath && keyboard == 0 && around == 0) bottom else 0
        overlaps = under > 0
        val leads = layoutDirection == LAYOUT_DIRECTION_LTR
        pages.setPadding(maxOf(bars.left + around, if (leads) beside else 0), maxOf(bars.top + around, above), maxOf(bars.right + around, if (leads) 0 else beside), if (under > 0) 0 else maxOf(bottom, keyboard) + around)
        measureRoom()
        sheets.setPadding(bars.left + margin, bars.top + margin, bars.right + margin, maxOf(bottom, keyboard + covered))
        start.dispatchApplyWindowInsets(insets)
        val left = WindowInsetsCompat.Builder().setInsets(Type.systemBars(), Insets.of(0, 0, 0, under)).build().toWindowInsets()
        if (left != null) pages.dispatchApplyWindowInsets(left)
        WindowInsetsCompat.CONSUMED.toWindowInsets()?.let(sheets::dispatchApplyWindowInsets)
        return insets
    }

    override fun onRtlPropertiesChanged(layoutDirection: Int) {
        super.onRtlPropertiesChanged(layoutDirection)
        requestApplyInsets()
        invalidate()
    }

    private fun measureRoom() {
        room = pages.run { Rect(paddingLeft.toFloat(), paddingTop.toFloat(), maxOf(paddingLeft, this@PageStage.width - paddingRight).toFloat(), maxOf(paddingTop, this@PageStage.height - paddingBottom).toFloat()) }
    }

    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        super.onSizeChanged(width, height, oldWidth, oldHeight)
        measureRoom()
    }

    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) finger = Offset(event.x, event.y)
        watchers.forEach { it(event) }
        return super.dispatchTouchEvent(event)
    }

    override fun onInterceptHoverEvent(event: MotionEvent): Boolean {
        watchers.forEach { it(event) }
        return super.onInterceptHoverEvent(event)
    }

    override fun dispatchDraw(canvas: Canvas) {
        if (node == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.S || !canvas.isHardwareAccelerated) return super.dispatchDraw(canvas)
        node.setPosition(0, 0, width, height)
        val into = node.beginRecording(width, height)
        try {
            background?.draw(into)
            super.dispatchDraw(into)
        } finally {
            node.endRecording()
        }
        canvas.drawRenderNode(node)
    }

    override fun drawChild(canvas: Canvas, child: View, drawingTime: Long): Boolean {
        val shared = page != null && strip != null && child === pages && goesOn && beside > 0 && canvas.isHardwareAccelerated
        if (!shared || Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return super.drawChild(canvas, child, drawingTime)
        page!!.setPosition(0, 0, width, height)
        val more = try {
            super.drawChild(page.beginRecording(width, height), child, drawingTime)
        } finally {
            page.endRecording()
        }
        drawStrip(canvas, page, strip!!)
        canvas.drawRenderNode(page)
        return more
    }

    /** The strip beside the page: the page mirrored at its edge, too blurred to read. */
    @TargetApi(Build.VERSION_CODES.S)
    private fun drawStrip(canvas: Canvas, page: RenderNode, strip: RenderNode) {
        val leads = layoutDirection == LAYOUT_DIRECTION_LTR
        val edge = (if (leads) beside else width - beside) + pages.translationX.toInt()
        val past = (soft * 2.5f).toInt()
        val (from, to) = if (leads) 0 to edge else edge to width
        val (top, bottom) = pages.paddingTop to height - pages.paddingBottom
        if (from >= to || top >= bottom) return
        val left = if (leads) from else from - past
        strip.setPosition(left, top, if (leads) to + past else to, bottom)
        strip.setRenderEffect(RenderEffect.createBlurEffect(soft, soft, Shader.TileMode.CLAMP))
        val into = strip.beginRecording()
        try {
            into.translate(-left.toFloat(), -top.toFloat())
            into.drawRenderNode(page)
            into.scale(-1f, 1f, edge.toFloat(), 0f)
            into.drawRenderNode(page)
        } finally {
            strip.endRecording()
        }
        canvas.save()
        canvas.clipRect(from, top, to, bottom)
        canvas.drawRenderNode(strip)
        canvas.restore()
    }

    override fun onDescendantInvalidated(child: View, target: View) {
        super.onDescendantInvalidated(child, target)
        onRedraw?.invoke()
    }

    private companion object {
        const val CARD = 28f
        const val SHADE = 0x59
        const val SOFT = 18f
        const val GLIDE_MS = 280L
    }
}

internal fun View.hide(on: Boolean) {
    importantForAccessibility = if (on) View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS else View.IMPORTANT_FOR_ACCESSIBILITY_AUTO
}
