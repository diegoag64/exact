package exact.android

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.view.MotionEvent
import android.view.View
import android.widget.FrameLayout
import exact.android.images.ImageStore
import java.time.Duration
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The highlight of a press stays in the boxes that cut the pressed element. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36, 37], manifest = Config.NONE, qualifiers = "mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PressClipTest {
    private val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
    private val scene = SceneState()
    private val images = ImageStore(activity, activity.assets, HttpTransport({ error("No HTTP") }, false), { it }) {}
    private val measurer = TextMeasurer(1f)
    private val vectors = ExactVectorRenderer(activity.assets)
    private val page = ExactCanvasView(
        activity, scene, measurer, images, vectors, ExactThemeState(), { _, _, _ -> }, { _, _ -> }, { _, _, _, _, _ -> }, {},
    )
    private val image = Bitmap.createBitmap(200, 200, Bitmap.Config.ARGB_8888)

    init {
        fill()
        scene.roots = intArrayOf(1)
        activity.setContentView(page)
        layout(page)
    }

    private fun fill() {
        node(1, 0, 0f, 0f, 200f, 200f).children = intArrayOf(2, 4)
        // A card with round corners, and a list that shows a part of its row.
        node(2, 1, 10f, 10f, 100f, 100f).run {
            children = intArrayOf(3)
            clipEnabled = true
            clipW = 100f
            clipH = 100f
            radiusTL = 20f
            radiusTR = 20f
        }
        node(3, 2, 0f, 0f, 100f, 40f).flags = FLAG_PRESSABLE
        node(4, 1, 10f, 120f, 100f, 50f).run {
            children = intArrayOf(5)
            flags = FLAG_SCROLLS
            contentWidth = 100f
            contentHeight = 200f
        }
        node(5, 4, 0f, 30f, 100f, 40f).flags = FLAG_PRESSABLE
    }

    @After fun finish() = images.shutdown()

    private fun node(id: Int, parent: Int, x: Float, y: Float, width: Float, height: Float) = SceneNode(id).also {
        it.parentId = parent
        it.x = x
        it.y = y
        it.width = width
        it.height = height
        scene.nodes[id] = it
    }

    private fun layout(view: View) {
        val size = View.MeasureSpec.makeMeasureSpec(200, View.MeasureSpec.EXACTLY)
        view.measure(size, size)
        view.layout(0, 0, 200, 200)
    }

    private fun expect(view: View, vararg points: Triple<Int, Int, Boolean>) {
        // The wave waits in a list until the press is no scroll, and then spreads.
        repeat(2) {
            image.eraseColor(Color.TRANSPARENT)
            view.draw(Canvas(image))
            shadowOf(activity.mainLooper).idleFor(Duration.ofSeconds(1))
        }
        for ((x, y, lit) in points) assertEquals("($x, $y)", lit, image.getPixel(x, y) != Color.TRANSPARENT)
    }

    private fun press(x: Float, y: Float) {
        page.dispatchTouchEvent(MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, x, y, 0))
        shadowOf(activity.mainLooper).idleFor(Duration.ofSeconds(1))
    }

    @Test fun aCardCutsTheHighlightOfItsRow() {
        press(60f, 30f)
        expect(page, Triple(60, 12, true), Triple(12, 45, true), Triple(12, 12, false), Triple(107, 12, false))
    }

    @Test fun aListCutsTheHighlightOfARowThatItShowsInPart() {
        press(60f, 160f)
        expect(page, Triple(60, 152, true), Triple(60, 168, true), Triple(60, 175, false))
    }

    @Test fun aWholeNewSceneKeepsTheHighlight() {
        press(60f, 30f)
        val old = scene.nodes.getValue(2)
        fill()
        // The scene uses the old nodes again for others.
        old.clipW = 0f
        old.clipH = 0f
        expect(page, Triple(60, 12, true), Triple(12, 12, false))
    }

    @Test fun theCardStandsStillWhileItsButtonTurns() {
        val primitives = CanvasPrimitives(1f, measurer, vectors, ExactThemeState())
        lateinit var ripple: PressRipple
        val layer = object : View(activity) {
            override fun onDraw(canvas: Canvas) { ripple.drawForTarget(canvas, scene, primitives = primitives) }
        }
        ripple = PressRipple(layer, 1f)
        val frame = FrameLayout(activity).apply {
            addView(layer)
            layout(this)
        }
        val turned = GestureController.TransformState().apply {
            rotateDeg = 90f
            scale = 2f
            scaleY = 2f
        }
        ripple.pressNode(scene, scene.nodes.getValue(3), hitTestScene(scene, 0, { null }, 60f, 30f), Color.RED, turned)
        // The button stands on its end now, from y = -70 to 130, and the card ends at 110.
        expect(frame, Triple(60, 100, true), Triple(60, 5, false), Triple(60, 115, false), Triple(25, 60, true), Triple(105, 60, false))
    }
}
