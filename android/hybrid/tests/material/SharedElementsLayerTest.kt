package exact.android

import android.app.Activity
import android.graphics.Color
import android.graphics.HardwareRenderer
import android.graphics.PixelFormat
import android.graphics.RenderNode
import android.media.ImageReader
import android.view.View
import exact.android.images.ImageStore
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** An element that flies to another place passes over a field, which is a view above the canvas. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [36], manifest = Config.NONE, qualifiers = "mdpi")
class SharedElementsLayerTest {
    private val controller = Robolectric.buildActivity(Activity::class.java).setup()
    private val activity = controller.get()
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val page = FieldScrollLayout(activity)
    private val canvas = ExactCanvasView(
        activity, scene, TextMeasurer(1f), images, ExactVectorRenderer(activity.assets), ExactThemeState(),
        { _, _, _ -> }, { _, _ -> }, { _, _, _, _, _ -> }, {},
    )
    private val fields = ExactFieldHost(
        activity, activity.packageName, page, scene, canvas, onDispatchText = { _, _, _, _, _, _ -> },
        onDispatchEnd = { _, _, _, _, _, _ -> }, onDispatchFocus = { _, _, _, _ -> },
    )
    private val window = RenderNode("window").apply { setPosition(0, 0, 400, 100) }
    private val reader = ImageReader.newInstance(400, 100, PixelFormat.RGBA_8888, 1)
    private val renderer = HardwareRenderer().apply {
        setSurface(reader.surface)
        setContentRoot(window)
    }

    private fun node(id: Int, left: Float, across: Float, colour: Int) = SceneNode(id).apply {
        parentId = if (id == 1) 0 else 1
        kind = KIND_BOX
        x = left
        width = across
        height = 40f
        bgColor = colour
        scene.nodes[id] = this
    }

    /** A box with the shared name `label`. */
    private fun label(id: Int, left: Float) = node(id, left, 40f, Color.GREEN).also {
        val name = "label".toByteArray()
        val record = ByteBuffer.allocate(5 + name.size).order(ByteOrder.LITTLE_ENDIAN)
        record.put(0x26).putInt(name.size).put(name).rewind()
        scene.shared.read(scene, it, record)
    }

    /** The colours at these places, 20 from the top. */
    private fun colours(vararg across: Int): List<Int> {
        page.draw(window.beginRecording())
        window.endRecording()
        val limit = System.nanoTime() + 20_000_000_000
        while (renderer.createRenderRequest().setWaitForPresent(true).syncAndDraw() and HardwareRenderer.SYNC_FRAME_DROPPED != 0) {
            assertTrue("The renderer draws no frame", System.nanoTime() < limit)
            Thread.sleep(2)
        }
        return reader.acquireNextImage().use { frame ->
            val plane = frame.planes[0]
            across.map { x ->
                fun channel(i: Int) = plane.buffer.get(20 * plane.rowStride + x * plane.pixelStride + i).toInt() and 255
                Color.rgb(channel(0), channel(1), channel(2))
            }
        }
    }

    @Test fun aFlyingElementPassesOverAField() {
        val root = node(1, 0f, 400f, Color.WHITE)
        label(2, 180f)
        root.children = intArrayOf(2)
        scene.roots = intArrayOf(1)
        page.addView(canvas)
        activity.setContentView(page)
        controller.windowFocusChanged(true)
        scene.shared.view = canvas
        scene.shared.commit(scene, false)

        // The label moves to the left end, and a field takes the rest of the row.
        val field = node(4, 60f, 300f, Color.MAGENTA).apply { kind = KIND_FIELD }
        scene.editableIds.add(field.id)
        scene.shared.leave(scene, intArrayOf(2))
        scene.nodes.remove(2)
        val label = label(3, 0f)
        root.children = intArrayOf(label.id, field.id)
        scene.shared.commit(scene, false)
        fields.sync(darkMode = false)
        val across = View.MeasureSpec.makeMeasureSpec(400, View.MeasureSpec.EXACTLY)
        page.measure(across, View.MeasureSpec.makeMeasureSpec(100, View.MeasureSpec.EXACTLY))
        page.layout(0, 0, 400, 100)

        fun move(to: DoubleArray?) {
            label.layoutSample = to
            scene.markEnclosingRowDirty(label.id)
            canvas.layoutFrame()
        }
        move(doubleArrayOf(180.0, 0.0, 40.0, 40.0))
        assertEquals("over the field", listOf(Color.WHITE, Color.GREEN, Color.MAGENTA), colours(20, 200, 300))
        move(doubleArrayOf(90.0, 0.0, 40.0, 40.0))
        assertEquals("on its way", listOf(Color.WHITE, Color.GREEN, Color.MAGENTA), colours(20, 110, 200))
        move(null)
        assertEquals("in its place", listOf(Color.GREEN, Color.MAGENTA, Color.MAGENTA), colours(20, 110, 200))

        renderer.destroy()
        reader.close()
        images.shutdown()
        controller.pause().stop().destroy()
    }
}
