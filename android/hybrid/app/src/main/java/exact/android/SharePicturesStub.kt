package exact.android

import android.content.Intent
import android.util.Log

@Suppress("UNUSED_PARAMETER")
internal inline fun ExactActivity.sharePictures(pictures: String, send: Intent, current: () -> Boolean) {
    Log.w("Exact", "Share refused. This app shares text and links only.")
}

internal inline val android.graphics.Canvas.isSharePicture get() = false

@Suppress("UNUSED_PARAMETER")
internal inline fun android.graphics.Canvas.missingShareContent(width: Float, height: Float) {}
