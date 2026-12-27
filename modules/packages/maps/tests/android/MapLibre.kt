package org.maplibre.android

import android.content.Context

object MapLibre {
    var ready = false
    fun getInstance(context: Context) { ready = true }
}
