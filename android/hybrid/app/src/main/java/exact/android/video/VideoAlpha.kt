package exact.android

import android.graphics.Canvas
import android.graphics.ColorMatrixColorFilter
import android.graphics.Paint
import android.graphics.PorterDuff
import android.graphics.PorterDuffXfermode
import android.view.TextureView
import android.view.View
import android.widget.FrameLayout

/** `alpha="stacked"`: the lower half of a video's frame is the mask of the upper half (LLP 1042). */
internal const val VIDEO_ALPHA = true

/**
 * Keeps [video] attached, so its player has a surface, without showing it. [page] draws it among
 * the other elements, where one below it can shine through.
 */
private class StackedVideoHolder(video: TextureView, private val page: View) : FrameLayout(page.context) {
    val mask = stackedVideoMask()

    init {
        addView(video)
    }

    override fun dispatchDraw(canvas: Canvas) {}

    override fun onDescendantInvalidated(child: View, target: View) = page.invalidate()
}

internal fun stackedVideoHolder(video: TextureView, page: View): View = StackedVideoHolder(video, page)

/** Keeps what is drawn already where the mask is bright. Luma, unlike red, holds no colour of the upper half. */
internal fun stackedVideoMask() = Paint().apply {
    xfermode = PorterDuffXfermode(PorterDuff.Mode.DST_IN)
    colorFilter = ColorMatrixColorFilter(
        FloatArray(20).apply {
            this[15] = 0.2126f
            this[16] = 0.7152f
            this[17] = 0.0722f
        },
    )
}

/** Draws [video], whose frame has twice [rows] rows, in a box of [w] by [h], scaled by its `object-fit`. */
internal fun Canvas.drawStackedVideo(video: TextureView, rows: Float, w: Float, h: Float, fitX: Float, fitY: Float) {
    val holder = video.parent as? StackedVideoHolder ?: return
    if (!isHardwareAccelerated || video.width == 0 || video.height == 0) return
    drawStackedFrame(rows, w, h, fitX, fitY, holder.mask) {
        it.scale(1f / video.width, 1f / video.height)
        video.draw(it)
    }
}

/** [frame] draws both halves in a box of one by one. */
internal fun Canvas.drawStackedFrame(
    rows: Float, w: Float, h: Float, fitX: Float, fitY: Float, mask: Paint, frame: (Canvas) -> Unit,
) {
    // The first and last row stay out: a filter would mix them with the other half.
    val row = h / (rows - 2f).coerceAtLeast(1f)
    fun half(first: Float) {
        val save = save()
        translate(0f, -(first + 1f) * row)
        scale(w, 2f * rows * row)
        frame(this)
        restoreToCount(save)
    }
    val save = save()
    clipRect(0f, 0f, w, h)
    scale(fitX, fitY, w * 0.5f, h * 0.5f)
    clipRect(0f, 0f, w, h)
    saveLayer(0f, 0f, w, h, null)
    half(0f)
    saveLayer(0f, 0f, w, h, mask)
    half(rows)
    restoreToCount(save)
}
