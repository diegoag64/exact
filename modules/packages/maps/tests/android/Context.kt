package android.content

import android.content.res.AssetManager
import android.content.res.Resources

open class Context {
    val resources = Resources()
    val assets = AssetManager()
}
