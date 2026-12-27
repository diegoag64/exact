package exact.android

import android.app.Activity
import android.graphics.Canvas
import android.util.Log
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.TextureView
import android.view.View
import android.widget.FrameLayout
import kotlin.math.roundToInt
import dev.exact.shell.ExactAppSurface
import dev.exact.shell.ExactWorldSurface
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** A mounted canvas that names a surface. */
internal class ShownSurface(val node: Int, val generation: Int, val name: String, val args: ByteArray) {
    fun isSame(other: ShownSurface): Boolean = node == other.node && generation == other.generation

    companion object {
        fun read(rows: ByteArray): List<ShownSurface> {
            val buffer = ByteBuffer.wrap(rows).order(ByteOrder.LITTLE_ENDIAN)
            fun field() = ByteArray(buffer.int).also(buffer::get)
            val shown = ArrayList<ShownSurface>()
            while (buffer.hasRemaining()) {
                shown.add(ShownSurface(buffer.int, buffer.int, String(field(), Charsets.UTF_8), field()))
            }
            return shown
        }
    }
}

internal const val APP_SURFACES = true

abstract class SurfaceCanvas(context: android.content.Context) : KeyCanvas(context) {
    internal val surfaces = ArrayList<CanvasSurface>(4)

    internal fun changeSurface(view: CanvasSurface, add: Boolean) {
        if (add) surfaces.add(view) else surfaces.remove(view)
        view.dirty()
        invalidate()
    }

    override fun draw(canvas: Canvas) {
        for (view in surfaces) view.beginFrame()
        super.draw(canvas)
        // A culled node still owns its swapchain. Consume pending buffers so Vulkan can present again.
        for (current in surfaces) {
            if (current.painted || current.texture.width == 0 || !canvas.isHardwareAccelerated) continue
            val save = canvas.save()
            canvas.clipRect(0f, 0f, 0f, 0f)
            current.texture.draw(canvas)
            canvas.restoreToCount(save)
        }
    }

    internal fun hasSurface(node: SceneNode) = surfaces.any { it.matches(node) }

    internal fun hasSurfaceDescendant(id: Int) = surfaces.any { id in it.ancestors }

    internal fun drawSurface(node: SceneNode, canvas: Canvas, width: Float, height: Float, corners: android.graphics.Path?) {
        val view = surfaces.find { it.matches(node) } ?: return
        canvas.drawPageTexture(corners) { view.draw(canvas, width, height) }
    }
}

/** Keep the producer attached even while its node is outside the page. */
internal class CanvasSurface(
    private val row: ShownSurface,
    texture: TextureView,
    private val page: ExactCanvasView,
    private val listener: ExactWorldSurface.Listener,
) : TextureHolder(texture, page) {
    val ancestors = HashSet<Int>()
    var painted = false

    fun beginFrame() {
        painted = false
        ancestors.clear()
        page.scene.markAncestors(row.node, ancestors)
    }

    var ready = false
        set(value) {
            field = value
            dirty()
            page.invalidate()
        }

    // A cached row would otherwise replay the previous frame without updating the texture.
    fun dirty() = page.scene.markEnclosingRowDirty(row.node)

    override fun onDescendantInvalidated(child: View, target: View) {
        dirty()
        super.onDescendantInvalidated(child, target)
    }

    fun matches(node: SceneNode) = node.id == row.node && node.generation == row.generation

    // The page supplies the animated size when it paints this node.
    override fun onLayout(changed: Boolean, l: Int, t: Int, r: Int, b: Int) {}

    fun draw(canvas: Canvas, width: Float, height: Float) {
        if (!canvas.isHardwareAccelerated || width <= 0f || height <= 0f) return
        val w = width.roundToInt().coerceAtLeast(1)
        val h = height.roundToInt().coerceAtLeast(1)
        val limit = minOf(8192, canvas.maximumBitmapWidth, canvas.maximumBitmapHeight)
        if (w > limit || h > limit) {
            listener.onFailure("Surface is ${w}x$h pixels. Reduce each canvas dimension to $limit pixels or less.")
            return
        }
        if (texture.width != w || texture.height != h) texture.layout(0, 0, w, h)
        // The first draw creates the SurfaceTexture. Hide it until Vulkan presents.
        if (!ready) canvas.clipRect(0f, 0f, 0f, 0f)
        canvas.scale(width / w, height / h)
        painted = true
        texture.draw(canvas)
    }
}

/**
 * The host of an app whose own Rust types draw its canvases (LLP 1009), in place of the one that
 * holds a game.
 */
internal class ExactWorldHost {
    private class Mounted(val row: ShownSurface) {
        lateinit var surface: ExactAppSurface
        lateinit var view: CanvasSurface
        var ending = false

        /** Read and written on the owner thread. */
        val report = SurfaceReport(row)
    }

    /** Set on the main thread and read on both. */
    @Volatile private lateinit var activity: ExactActivity
    private lateinit var root: FrameLayout
    private lateinit var page: ExactCanvasView
    private lateinit var record: (String, String) -> Unit
    // Publish immutable snapshots to the owner thread. An ended generation retains only its report.
    @Volatile private var mounted = emptyList<Mounted>()
    @Volatile private var ended = emptyList<SurfaceReport>()
    private var started = false
    private var resumed = false
    private var focused = false
    private var destroyed = false

    fun attach(
        activity: Activity,
        rootLayout: FrameLayout,
        canvasView: ExactCanvasView,
        onRecord: (String, String) -> Unit,
        @Suppress("UNUSED_PARAMETER") onWake: () -> Unit = {},
    ) {
        root = rootLayout
        record = onRecord
        page = canvasView
        this.activity = activity as ExactActivity
        // The owner thread starts the page before the activity has its views.
        activity.owner.execute { activity.sessionHandle.takeIf { it != 0L }?.let(::turned) }
    }

    fun latestRecord(): String? = null

    /** What the page shows and sends, after each turn on the owner thread. */
    fun turned(session: Long) {
        if (!::activity.isInitialized) return
        SurfaceNative.takeShown(session)?.let { bytes ->
            val shown = ShownSurface.read(bytes)
            activity.postOwnerResult { show(shown) }
        }
        while (true) {
            val message = Native.takeSurfaceMessage(session) ?: break
            if (message.size != 2) {
                Log.e("Exact", "Expected a surface name and message from the session.")
                continue
            }
            val (name, text) = message
            activity.postOwnerResult { post(name, text) }
        }
        // The scene that this turn gave can have the canvas of a text that waits.
        for (current in mounted) retry(current.report)
        for (report in ended) retry(report)
    }

    private fun retry(report: SurfaceReport) {
        if (report.waits) activity.owner.execute { hear(report) }
    }

    private fun show(shown: List<ShownSurface>) {
        if (destroyed) return
        // Release outgoing panes before counting replacements from the same turn.
        for (current in mounted) {
            if (shown.none(current.row::isSame)) unmount(current)
        }
        ended = ended.filter { shown.any(it.row::isSame) }
        for (row in shown) {
            val current = mounted.find { it.row.isSame(row) }
            when {
                current != null -> current.surface.setArgs(row.args)
                ended.any { it.row.isSame(row) } -> continue
                mounted.count { !it.ending } < 4 -> mount(row)
                else -> {
                    val report = SurfaceReport(row)
                    ended = ended + report
                    activity.owner.execute {
                        report.failure = "At most 4 app surfaces can be mounted at a time. Remove one before showing \"${row.name}\"."
                        Log.e("Exact", "surface ${row.name}: ${report.failure}")
                        hear(report)
                    }
                }
            }
        }
    }

    private fun mount(row: ShownSurface) {
        val next = Mounted(row)
        val hear = Runnable { activity.owner.execute { if (next in mounted) hear(next.report) } }
        val listener = object : ExactWorldSurface.Listener {
            // The surface has shown its first picture.
            override fun onReady() {
                if (next in mounted) next.view.ready = true
            }

            override fun onFailure(message: String) {
                if (next !in mounted || next.ending) return
                next.ending = true
                activity.owner.execute {
                    // Preserve unread messages before destroying their native queue.
                    val report = next.report
                    val pending = generateSequence(report.take).toCollection(ArrayDeque())
                    report.take = { pending.removeFirstOrNull() }
                    report.failure = message
                    // Size refusals come from draw. Detach on a later main-thread turn.
                    activity.postOwnerResult {
                        if (next !in mounted) return@postOwnerResult
                        ended = ended + report
                        unmount(next)
                    }
                    hear(report)
                }
            }

            override fun onRecord(json: String) {
                if (next in mounted) record(row.name, json)
            }
        }
        next.report.take = { next.surface.takeMessage() }
        next.surface = ExactAppSurface(activity, row.name, listener, hear, SurfaceGlyphs(checkNotNull(page.primitives.measurer.fonts)))
        next.surface.setArgs(row.args)
        val texture = TextureView(activity)
        texture.surfaceTextureListener = next.surface
        next.view = CanvasSurface(row, texture, page, listener)
        mounted = mounted + next
        root.addView(next.view, 0, FrameLayout.LayoutParams(0, 0))
        page.changeSurface(next.view, true)
        hear.run()
        if (started) next.surface.onStart()
        if (resumed) next.surface.onResume()
        next.surface.onWindowFocusChanged(focused)
    }

    private fun unmount(last: Mounted) {
        mounted = mounted - last
        page.changeSurface(last.view, false)
        last.surface.onDestroy()
        root.removeView(last.view)
    }

    /** Gives the page each text of `report` in turn, on the owner thread. */
    private fun hear(report: SurfaceReport) {
        val session = activity.sessionHandle
        if (session == 0L) return
        val gave = report.give { failed, text ->
            val row = report.row
            SurfaceNative.report(session, row.node, row.generation, failed, text, activity.nowMs())
        }
        if (gave) activity.drainOwner()
    }

    private fun post(name: String, text: String) {
        var found = false
        for (current in mounted) {
            if (current.row.name != name || current.ending) continue
            found = true
            val why = when (current.surface.postMessage(text)) {
                ExactWorldSurface.POST_ACCEPTED -> continue
                ExactWorldSurface.POST_FULL -> "its earlier messages wait"
                ExactWorldSurface.POST_OVERSIZED -> "it is too long"
                else -> "the surface is not mounted"
            }
            Log.w("Exact", "a message for surface $name was dropped: $why")
        }
        if (!found) Log.w("Exact", "a message for surface $name was dropped: the surface is not mounted")
    }

    fun onStart() {
        started = true
        for (current in mounted) current.surface.onStart()
    }

    fun onStop() {
        started = false
        for (current in mounted) current.surface.onStop()
    }

    fun onPause() {
        resumed = false
        for (current in mounted) current.surface.onPause()
    }

    fun onResume() {
        resumed = true
        for (current in mounted) current.surface.onResume()
    }

    fun onDestroy() {
        destroyed = true
        for (current in mounted) unmount(current)
        ended = emptyList()
    }

    fun onWindowFocusChanged(hasFocus: Boolean) {
        focused = hasFocus
        for (current in mounted) current.surface.onWindowFocusChanged(hasFocus)
    }

    fun onTrimMemory(level: Int) {
        for (current in mounted) current.surface.onTrimMemory(level)
    }

    // The page keeps the keys and the pointer.
    fun dispatchKeyEvent(@Suppress("UNUSED_PARAMETER") event: KeyEvent): Boolean = false

    fun dispatchGenericMotionEvent(@Suppress("UNUSED_PARAMETER") event: MotionEvent): Boolean = false

}

/** The texts of one canvas that the page has yet to hear: its messages, then why it failed. */
internal class SurfaceReport(val row: ShownSurface) {
    var take: () -> String? = { null }
    var failure: String? = null
    private var held: String? = null
    private var failed = false

    /** Whether the page did not have the canvas for a text. */
    var waits = false
        private set

    /** Calls `page` with each text until it takes one no more. Answers whether it took any. */
    fun give(page: (failed: Boolean, text: String) -> Boolean): Boolean {
        var gave = false
        while (true) {
            val text = held ?: take()
            val why = if (text == null && !failed) failure else null
            val next = text ?: why
            if (next == null) {
                waits = false
                return gave
            }
            if (!page(why != null, next)) {
                held = text
                waits = true
                return gave
            }
            held = null
            failed = failed || why != null
            gave = true
        }
    }
}

/** The activity asks this queue after each turn. A game's one keeps the page's messages here. */
internal class ExactWorldPostQueue {
    fun isNotEmpty(): Boolean = false

    fun clearRetryScheduled() {}

    fun drainOnOwner(
        sessionHandle: Long,
        worldHost: ExactWorldHost,
        @Suppress("UNUSED_PARAMETER") scheduleRetry: () -> Unit,
    ) = worldHost.turned(sessionHandle)
}
