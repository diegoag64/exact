package dev.exact.canvas

import android.app.Activity
import android.graphics.BlendMode
import android.graphics.HardwareRenderer
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RenderNode
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.Choreographer
import android.view.MotionEvent
import android.view.Surface
import android.view.View

/**
 * The activity a headset session runs in (docs/quest.md): a headset app's OpenXR artifact (app.json
 * `host.android.xr`) hands the runtime this activity, which it reads over JNI (`gpu/openxr/src/java.rs`) as the GPU
 * module makes its device. Set as each activity is made, before the host boots, and cleared when that activity goes.
 */
object Immersive {
    @JvmField @Volatile var activity: Activity? = null

    /** The activity's page, which the headset can show on a panel (docs/quest.md, "The page on a panel"). */
    @Volatile internal var page: View? = null
    @Volatile private var panel: PagePanel? = null

    /** The page's density, in the display's ([Device.scale]). A headset's panel raises it ([drawPage]), so that the
     * panel has more pixels than the display shows of it. A view Android measures itself keeps the display's density. */
    @Volatile internal var pageScale = 1f

    /** The page is laid out at [width] by [height] pixels, [scale] times the display's density, and drawn into
     * [surface] too, from now on. False where there is no page to draw. */
    @JvmStatic fun drawPage(surface: Surface, width: Int, height: Int, scale: Float): Boolean {
        val activity = activity ?: return false
        val page = page ?: return false
        pageScale = scale
        panel = PagePanel(activity, page, surface, scale)
        // The host hears the new density with the window's new size (`ExactActivity.window`).
        page.post { activity.window.setLayout(width, height) }
        return true
    }

    /** Where the hands point on the panel ([on]: anywhere), in the page's pixels, whether they press there, and how hard
     * a thumbstick is pushed there, right ([across]) and [down] the page, each at most 1. */
    @JvmStatic fun pagePoint(on: Boolean, pressed: Boolean, x: Float, y: Float, across: Float, down: Float) {
        panel?.point(on, pressed, x, y, across, down)
    }

    /** The part of the page the panel shows, which is all that is drawn for it, in pixels. Called on the session's
     * thread; once it returns from an empty part, nothing draws into the panel's surface. */
    @JvmStatic fun pageShows(x: Int, y: Int, width: Int, height: Int) { panel?.shows(Rect(x, y, x + width, y + height)) }

    /** Whether this app is a headset app: the manifest's `dev.exact.xr` meta-data, which `host.android.xr` adds. */
    fun headset(activity: Activity): Boolean = try {
        val info = activity.packageManager.getApplicationInfo(activity.packageName, android.content.pm.PackageManager.GET_META_DATA)
        info.metaData?.getString("dev.exact.xr") != null
    } catch (_: Exception) {
        false
    }
}

/** [page] drawn into [surface] as well as its window, after each frame the window draws. [scale] sizes the pointer. */
private class PagePanel(private val activity: Activity, private val page: View, surface: Surface, private val scale: Float) {
    private companion object {
        /** A thumbstick pushed all the way scrolls this far in a second, CSS pixels. */
        const val SCROLL = 600f
        /** What is under the pointer is asked again after this long, ns: the hand moves over the page. */
        const val ASK = 150_000_000L
        /** A step makes up for no more than this, ns. */
        const val LATE = 50_000_000L
    }

    private val main = Handler.createAsync(Looper.getMainLooper())
    private val node = RenderNode("exact page panel")
    private val blank = RenderNode("exact page panel, away")
    private val renderer = HardwareRenderer().apply {
        // The page is clear where its canvas is.
        isOpaque = false
        setContentRoot(node)
        setSurface(surface)
    }
    @Volatile private var part = Rect()
    private val shows get() = !part.isEmpty
    private val next = Runnable { draw() }

    // The pointer, on the main thread: a dot on the page, and a finger while it presses.
    private val dot = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xffffffff.toInt() }
    private val rim = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xff202020.toInt(); style = Paint.Style.STROKE; strokeWidth = 3f * scale }
    private var pointing = false
    private var pressing = false
    private var x = 0f
    private var y = 0f
    private var downAt = 0L

    // A thumbstick pushed this way ([Immersive.pagePoint]) scrolls what is under the pointer, a step at each frame.
    private var across = 0f
    private var down = 0f
    private var scroll: ((Float, Float) -> Unit)? = null
    private var askedAt = 0L
    private var steppedAt = 0L
    private val step = object : Choreographer.FrameCallback {
        override fun doFrame(now: Long) {
            val view = (activity as? ExactActivity)?.view
            if (across == 0f && down == 0f || !shows || view?.started != true) { scroll = null; askedAt = 0L; steppedAt = 0L; return }
            val far = if (steppedAt == 0L) 0f else SCROLL * Device.scale(activity) * (now - steppedAt).coerceAtMost(LATE) / 1e9f
            steppedAt = now
            scroll?.invoke(across * far, down * far)
            if (now - askedAt > ASK) {
                askedAt = now
                view.ask(x - view.x, y - view.y) { under -> scroll = view.scrolling.pushed(under) }
            }
            Choreographer.getInstance().postFrameCallback(this)
        }
    }

    init {
        main.post {
            page.viewTreeObserver.addOnDrawListener { drawSoon() }
            draw()
        }
    }

    /** After the window's own drawing, which leaves every view's display list recorded. */
    private fun drawSoon() {
        main.removeCallbacks(next)
        main.post(next)
    }

    private fun draw() {
        if (!shows) return
        val part = part
        node.setPosition(part)
        val canvas = node.beginRecording()
        try {
            canvas.translate(-part.left.toFloat(), -part.top.toFloat())
            page.draw(canvas)
            if (pointing) {
                val r = (if (pressing) 7f else 10f) * scale
                canvas.drawCircle(x, y, r, dot)
                canvas.drawCircle(x, y, r, rim)
            }
        } finally { node.endRecording() }
        // Not held while recording: a view's drawing can wait for the thread that calls [shows].
        synchronized(renderer) { if (shows) renderer.createRenderRequest().syncAndDraw() }
    }

    fun point(on: Boolean, pressed: Boolean, px: Float, py: Float, across: Float, down: Float) {
        main.post {
            if (on) { x = px; y = py }
            this.across = across; this.down = down
            if (across != 0f || down != 0f) Choreographer.getInstance().run { removeFrameCallback(step); postFrameCallback(step) }
            val action = when {
                pressed && !pressing -> MotionEvent.ACTION_DOWN
                pressed -> MotionEvent.ACTION_MOVE
                pressing && on -> MotionEvent.ACTION_UP
                pressing -> MotionEvent.ACTION_CANCEL
                else -> -1
            }
            pointing = on; pressing = pressed
            if (action >= 0) touch(action)
            drawSoon()
        }
    }

    private fun touch(action: Int) {
        val now = SystemClock.uptimeMillis()
        if (action == MotionEvent.ACTION_DOWN) downAt = now
        val finger = MotionEvent.PointerProperties().apply { id = 0; toolType = MotionEvent.TOOL_TYPE_FINGER }
        val at = MotionEvent.PointerCoords().also { it.x = x; it.y = y; it.pressure = 1f; it.size = 1f }
        val event = MotionEvent.obtain(
            downAt, now, action, 1, arrayOf(finger), arrayOf(at), 0, 0, 1f, 1f, 0, 0, android.view.InputDevice.SOURCE_TOUCHSCREEN, 0,
        )
        try { activity.dispatchTouchEvent(event) } finally { event.recycle() }
    }

    fun shows(next: Rect) {
        synchronized(renderer) {
            part = next
            if (shows) {
                renderer.setContentRoot(node)
                renderer.start()
            } else {
                // Left clear, so that the panel does not come back with an old picture. Then waits for what is being drawn.
                blank.setPosition(0, 0, page.width, page.height)
                blank.beginRecording().drawColor(0, BlendMode.CLEAR)
                blank.endRecording()
                renderer.setContentRoot(blank)
                renderer.createRenderRequest().syncAndDraw()
                renderer.stop()
            }
        }
        if (shows) drawSoon()
    }
}
