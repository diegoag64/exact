package exact.android

import android.app.Activity
import android.graphics.Canvas
import android.graphics.Color
import android.view.View.MeasureSpec
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * Which fonts make a line higher, in a font without a line gap. `line_height/LineHeightTest.kt` has the same checks
 * for one with a gap.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE, qualifiers = "mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class LineFontsTest {
    private val activity = Robolectric.buildActivity(Activity::class.java).setup().get()
    private val measurer = PlanTextMeasurer(1f, null, null)
    private val out = FloatArray(3)

    /** The height and the baseline of a text whose last word has a size of its own, as measured and as drawn. */
    private fun shape(last: Float, width: Float, limit: Int, wraps: Boolean): Pair<Int, Int> {
        val words = listOf("One two three four five " to 16f, "six" to last)
        val scene = SceneState()
        val label = SceneNode(1).apply {
            kind = KIND_TEXT
            fontSize = 16f
            maxLines = limit
            textFlags = if (wraps) 128 else 192
            children = intArrayOf(2, 3)
        }
        val runs = ByteBuffer.allocate(2 * 29).order(ByteOrder.LITTLE_ENDIAN)
        var end = 0
        words.forEachIndexed { index, (word, size) ->
            scene.nodes[index + 2] = SceneNode(index + 2).apply {
                kind = KIND_TEXT
                parentId = 1
                text = word
                fontSize = size
            }
            end += word.length
            runs.putInt(end).putFloat(size).putShort(400).putShort(0).put(0).put(0).putFloat(0f).put(ByteArray(11))
        }
        val text = words.joinToString("") { it.first }
        // The core measures a line that cannot wrap without a width (`measure.rs`).
        val offer = if (wraps) width else Float.POSITIVE_INFINITY
        measurer.measureRuns(text, 16f, 400, 0, false, 0f, 0f, false, offer, limit, out, runs.array())
        CanvasPrimitives(1f, measurer, ExactVectorRenderer(activity.assets), ExactThemeState())
            .drawParagraph(null, scene, label, width, Color.BLACK)
        val drawn = label.cachedLayout!!
        assertEquals("measured and drawn", out[1].toInt() to out[2].toInt(), drawn.height to drawn.getLineBaseline(0))
        return drawn.height to drawn.getLineBaseline(0)
    }

    @Test
    fun aWordBehindTheEllipsisCountsOnlyInALineThatCannotWrap() {
        for (limit in listOf(1, 2)) {
            assertEquals("limit $limit", shape(16f, 80f, limit, wraps = true), shape(48f, 80f, limit, wraps = true))
            assertTrue("limit $limit", shape(48f, 600f, limit, wraps = true).first > shape(16f, 600f, limit, wraps = true).first)
        }
        assertEquals(shape(48f, 600f, 1, wraps = false), shape(48f, 80f, 1, wraps = false))
    }

    @Test
    fun aClampedLineEndsInAnEllipsisAndHasNoCarriageReturn() {
        val draw = CanvasPrimitives(1f, measurer, ExactVectorRenderer(activity.assets), ExactThemeState())
        fun draw(source: String, room: Float) = SceneNode(1).apply {
            kind = KIND_TEXT
            fontSize = 16f
            maxLines = 1
            textFlags = 128
            text = source
            val width = measurer.drawPaintFor(this, Color.BLACK).measureText(source)
            draw.drawTextFast(Canvas(), this, width + room, Color.BLACK)
        }.cachedLayout
        assertNull(draw("Several words", 0f))
        assertEquals("\u2026", draw("Several words", -1f)!!.run { text.substring(getEllipsisStart(0)).take(1) })
        assertEquals("One two", draw("One\rtwo", 20f)!!.text.toString())
    }

    @Test
    fun aTallerGlyphMakesItsLineHigherInAContentSizedEditor() {
        val scene = SceneState()
        val node = SceneNode(1).apply {
            kind = KIND_FIELD
            flags = FLAG_EDITABLE or FLAG_FIELD_MULTILINE
            fontSize = 32f
            width = 300f
            fieldHints = FieldHints(CONTENT_SIZING_BIT, 0)
        }
        scene.nodes[1] = node
        scene.roots = intArrayOf(1)
        scene.editableIds.add(1)
        val page = FieldScrollLayout(activity)
        val fields = ExactFieldHost(
            activity, activity.packageName, page, scene, null,
            onDispatchText = { _, _, _, _, _, _ -> }, onDispatchEnd = { _, _, _, _, _, _ -> },
            onDispatchFocus = { _, _, _, _ -> },
        )
        fun height(text: String, line: Float): Int {
            measurer.measure(text, 32f, 400, 0, false, line, 0f, false, 300f, 0, out)
            node.text = text
            node.lineHeight = line
            node.height = out[1]
            scene.revision++
            fields.sync(darkMode = false)
            val size = MeasureSpec.makeMeasureSpec(400, MeasureSpec.EXACTLY)
            page.measure(size, size)
            page.layout(0, 0, 400, 400)
            val edit = fields.bindings.getValue(1).view
            assertFalse("$text scrolls", edit.canScrollVertically(1))
            // Android adds no spacing of an authored height after the last line.
            if (line == 0f) assertEquals(text, out[1], edit.layout.height.toFloat(), 1f)
            return edit.layout.height
        }
        val tall = "\u1019\u103C\u102D"
        val plain = height("H\nH", 0f)
        assertTrue(height("H$tall\nH", 0f) > plain)
        assertEquals(plain, height("H\nH", 0f))
        assertEquals(height("H\nH", 60f), height("H$tall\nH", 60f))
    }
}
