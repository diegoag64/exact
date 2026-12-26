package exact.android

import android.graphics.Canvas
import android.text.Spannable
import android.text.TextPaint
import java.util.TreeMap

internal const val INLINE_PARAGRAPHS = false
internal typealias PlanTextMeasurer = TextMeasurer

internal inline fun placeLines(text: Spannable, paint: TextPaint, density: Float, end: () -> Int) {}

internal fun SceneState.paragraphText(node: SceneNode, accessible: Boolean): String = node.text

internal fun CanvasPrimitives.drawParagraph(
    canvas: Canvas?, scene: SceneState, node: SceneNode, width: Float, ink: Int, view: ExactCanvasView? = null,
) {}

internal fun SceneState.runBackgrounds(paragraph: SceneNode): TreeMap<Int, Int>? = null

internal fun SceneState.runInks(paragraph: SceneNode, ink: Int): TreeMap<Int, Int>? = null
