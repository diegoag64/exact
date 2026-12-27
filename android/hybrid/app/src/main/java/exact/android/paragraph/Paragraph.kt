package exact.android

import android.graphics.Canvas
import android.graphics.Paint
import android.text.Layout
import android.text.Spannable
import android.text.SpannableString
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextPaint
import android.text.style.LineHeightSpan
import android.text.style.MetricAffectingSpan
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.TreeMap
import kotlin.math.roundToInt

internal const val INLINE_PARAGRAPHS = true

/** The room of a run's language tag, which zeros fill (`exact_schema::Language`). */
private const val LANGUAGE_BYTES = 11

internal class PlanTextMeasurer(density: Float, fonts: ExactFontRegistry?, shaper: Any?) :
    TextMeasurer(density, fonts, shaper) {
    fun measureRuns(
        text: String,
        fontSize: Float,
        fontWeight: Int,
        fontFamily: Int,
        italic: Boolean,
        lineHeight: Float,
        spacingDp: Float,
        tabularNums: Boolean,
        maxWidth: Float,
        maxLines: Int,
        out: FloatArray,
        runs: ByteArray?,
    ) {
        if (runs == null || text.isEmpty()) {
            measure(text, fontSize, fontWeight, fontFamily, italic, lineHeight, spacingDp, tabularNums, maxWidth, maxLines, out)
            return
        }
        if (TEXT_LANGUAGE && runs.size == LANGUAGE_BYTES) {
            inLanguage(ByteBuffer.wrap(runs).language()).measure(
                text, fontSize, fontWeight, fontFamily, italic, lineHeight, spacingDp, tabularNums, maxWidth, maxLines, out,
            )
            return
        }
        val paint = paintFor(fontSize, fontWeight, fontFamily, italic, tabularNums, spacingDp)
        val styled = styledText(text, runs, if (isMinContent(maxWidth)) Float.POSITIVE_INFINITY else maxWidth)
        val width = offerPx(maxWidth, styled, paint)
        measureLines(styled, paint, width, lineHeight, maxLines, out, isMinContent(maxWidth))
        val boxes = styled.getSpans(0, styled.length, LineBoxes::class.java).firstOrNull()
        // A negative limit asks for the last baseline.
        if (boxes != null && maxLines >= 0) {
            out[1] = boxes.bottom.toFloat()
            out[2] = boxes.baseline.toFloat()
        }
    }

    private fun styledText(text: String, runs: ByteArray, maxWidth: Float): Spannable {
        val result = if (INLINE_ATOMS) SpannableStringBuilder() else SpannableString(text)
        val buf = ByteBuffer.wrap(runs).order(ByteOrder.LITTLE_ENDIAN)
        var start = 0
        while (buf.hasRemaining()) {
            val end = buf.int
            val size = buf.float
            val weight = buf.short.toInt() and 0xFFFF
            val family = buf.short.toInt() and 0xFFFF
            val italic = buf.get().toInt() != 0
            val tabular = buf.get().toInt() != 0
            val spacing = buf.float
            val measurer = if (TEXT_LANGUAGE) inLanguage(buf.language()) else this
            val paint = measurer.paintFor(size, weight, family, italic, tabular, spacing)
            if (INLINE_ATOMS) {
                (result as SpannableStringBuilder).appendMeasured(text.substring(start, end), paint, offerPx(maxWidth, "", paint), density)
            } else if (end > start) result.setSpan(InlineStyle(paint), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            start = end
        }
        return result
    }

    private fun ByteBuffer.language(): String {
        val bytes = ByteArray(LANGUAGE_BYTES).also { get(it) }
        return String(bytes, Charsets.US_ASCII).trimEnd('\u0000')
    }
}

internal class InlineStyle(val style: LabelPaint, private val background: Int = 0) : MetricAffectingSpan() {
    private var showsLetters = true
    private var showsBackground = true

    companion object {
        /** Draw the backgrounds of the runs, then what [between] draws, then their letters. */
        fun drawApart(layout: Layout, canvas: Canvas, between: () -> Unit) {
            val runs = (layout.text as Spanned).getSpans(0, layout.text.length, InlineStyle::class.java)
            for (run in runs) run.showsLetters = false
            layout.draw(canvas)
            between()
            for (run in runs) {
                run.showsLetters = true
                run.showsBackground = false
            }
            layout.draw(canvas)
            for (run in runs) run.showsBackground = true
        }
    }

    override fun updateMeasureState(paint: TextPaint) {
        paint.textSize = style.textSize
        paint.letterSpacing = style.letterSpacing
        paint.typeface = style.typeface
        paint.fontFeatureSettings = style.fontFeatureSettings
        if (TEXT_LANGUAGE) paint.textLocales = style.textLocales
    }

    override fun updateDrawState(paint: TextPaint) {
        updateMeasureState(paint)
        paint.color = if (showsLetters) style.color else 0
        paint.bgColor = if (showsBackground) background else 0
        if (TEXT_DECORATION) {
            paint.isUnderlineText = style.isUnderlineText
            paint.isStrikeThruText = style.isStrikeThruText
        }
    }
}

/**
 * Gives each line the box of the fonts on it and of [strut], the paragraph's own, up to the offset
 * [end] of the text that shows. The edges of the lines round to pixels from the start of the text.
 */
internal class LineBoxes(private val strut: LineBox, private val density: Float, private val end: Int) : LineHeightSpan {
    var baseline = 0
        private set
    var bottom = 0
        private set

    override fun chooseHeight(
        text: CharSequence, start: Int, end: Int, spanstartv: Int, lineHeight: Int, fm: Paint.FontMetricsInt,
    ) {
        var (above, below) = strut.above to strut.below
        for (run in (text as Spanned).getSpans(start, minOf(end, this.end), InlineStyle::class.java)) {
            val box = run.style.lineBox(density)
            above = maxOf(above, box.above)
            below = maxOf(below, box.below)
        }
        val top = if (start == 0) 0 else bottom
        if (start == 0) baseline = above
        bottom = top + above + below
        val base = ((top + above) * density).roundToInt()
        // `lineHeight` is the top of the line.
        fm.ascent = lineHeight - base
        fm.descent = (bottom * density).roundToInt() - base
        fm.top = fm.ascent
        fm.bottom = fm.descent
    }
}

/** Gives the lines of a paragraph with runs the height of their fonts, if one of these has a line gap. */
internal inline fun placeLines(text: Spannable, paint: TextPaint, density: Float, end: () -> Int) {
    val runs = text.getSpans(0, text.length, InlineStyle::class.java)
    if (!paint.hasLineGap && runs.none { it.style.hasLineGap }) return
    text.setSpan(LineBoxes(paint.lineBox(density), density, end()), 0, text.length, Spanned.SPAN_INCLUSIVE_INCLUSIVE)
}

/**
 * Inline leaves have no layout boxes. The paragraph owns both their paint and their spoken text.
 * Each leaf comes with the nearest background inside the paragraph, whose own box paints the rest.
 */
internal fun SceneState.textRuns(
    node: SceneNode, accessible: Boolean, background: Int = 0, visit: (SceneNode, Int) -> Unit,
) {
    if (node.kind != KIND_TEXT || node.isCovered || (accessible && (node.isAxHidden || node.inert))) return
    if (node.children.isEmpty()) {
        if (node.text.isNotEmpty()) visit(node, background)
        return
    }
    for (id in if (PAINT_ORDER) node.readingChildren else node.children) {
        val run = nodes[id] ?: continue
        textRuns(run, accessible, if (run.bgColor ushr 24 != 0) run.bgColor else background, visit)
    }
}

internal fun SceneState.paragraphText(node: SceneNode, accessible: Boolean): String =
    if (node.children.isEmpty()) node.text
    else buildString { textRuns(node, accessible) { run, _ -> append(run.text) } }

internal fun SceneNode.paragraphInk(inherited: Int): Int = if (hasTextColor) textColor else inherited

private fun SceneState.paintsRuns(node: SceneNode): Boolean {
    for (id in node.children) {
        val run = nodes[id] ?: continue
        if (run.bgColor ushr 24 != 0 || paintsRuns(run)) return true
    }
    return false
}

/** One colour of each run, under the UTF-8 offset where the run ends in the glyphs' source. */
private fun SceneState.runColors(paragraph: SceneNode, color: (SceneNode, Int) -> Int): TreeMap<Int, Int> {
    val ends = TreeMap<Int, Int>()
    var end = 0
    textRuns(paragraph, accessible = false) { run, background ->
        end += run.text.encodeToByteArray().size
        ends[end] = color(run, background)
    }
    return ends
}

/** The backgrounds of the runs, or null when none is painted. */
internal fun SceneState.runBackgrounds(paragraph: SceneNode): TreeMap<Int, Int>? =
    if (paintsRuns(paragraph)) runColors(paragraph) { _, background -> background } else null

/** The text colours of the runs, or null when all have the paragraph's [ink]. */
internal fun SceneState.runInks(paragraph: SceneNode, ink: Int): TreeMap<Int, Int>? {
    if (paragraph.children.isEmpty()) return null
    var differs = false
    textRuns(paragraph, accessible = false) { run, _ -> if (run.paragraphInk(ink) != ink) differs = true }
    return if (differs) runColors(paragraph) { run, _ -> run.paragraphInk(ink) } else null
}

/** Draw a paragraph with the selection of [view], or only lay it out without a [canvas]. */
internal fun CanvasPrimitives.drawParagraph(
    canvas: Canvas?, scene: SceneState, node: SceneNode, width: Float, ink: Int, view: ExactCanvasView? = null,
) {
    val color = node.paragraphInk(ink)
    val layout = obtainLayout(node, width, color) {
        val text = SpannableStringBuilder()
        scene.textRuns(node, accessible = false) { run, background ->
            val paint = measurer.drawPaintFor(run, run.paragraphInk(color))
            text.append(node.layoutText(run.text), InlineStyle(paint, background), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        text
    }
    if (canvas == null) return
    if (TEXT_SELECTION && view != null) {
        // The platform draws the background of a run together with its letters, above any highlight.
        if (scene.selectable(node) && scene.paintsRuns(node)) {
            return InlineStyle.drawApart(layout, canvas) { scene.drawHighlight(view, canvas, node, shaped = false) }
        }
        scene.drawHighlight(view, canvas, node, shaped = false)
    }
    layout.draw(canvas)
}
