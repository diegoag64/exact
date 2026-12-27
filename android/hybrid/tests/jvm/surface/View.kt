package android.view

class KeyEvent

class MotionEvent

open class View(val context: android.content.Context) {
    open fun draw(canvas: android.graphics.Canvas) {}
    var invalidations = 0
    fun invalidate() { invalidations++ }
}

class TextureView(activity: android.app.Activity) {
    var surfaceTextureListener: Any? = null
    var frames = 0
    var width = 0
    var height = 0

    fun layout(l: Int, t: Int, r: Int, b: Int) {
        width = r - l
        height = b - t
    }

    fun draw(canvas: android.graphics.Canvas) {
        frames++
        if (!canvas.empty) canvas.pixels = listOf(width, height)
    }
}
