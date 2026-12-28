package exact.android.images

import android.content.Context
import android.content.res.AssetManager
import android.graphics.Bitmap
import exact.android.HttpTransport

typealias ImageTarget = Any
typealias ImageEventHost = Any
internal typealias ImageCacheKey = Any

data class ImageDemandSpec(
    val url: String,
    val widthPx: Int,
    val heightPx: Int,
    val fit: Int,
    val priority: Int,
)

/**
 * Zero-cost no-op `ImageStore` stub compiled into Android APKs that declare no images (`P9`, `LLP 1240.003` D4).
 */
class ImageStore(
    @Suppress("UNUSED_PARAMETER") context: Context,
    @Suppress("UNUSED_PARAMETER") assets: AssetManager,
    @Suppress("UNUSED_PARAMETER") transport: HttpTransport,
    @Suppress("UNUSED_PARAMETER") address: (String) -> String,
    @Suppress("UNUSED_PARAMETER") onBatchReady: () -> Unit,
) {
    fun drainReadyUrls(@Suppress("UNUSED_PARAMETER") out: MutableList<String>) {}
    fun onTrimMemory(@Suppress("UNUSED_PARAMETER") level: Int) {}
    fun hasAll(@Suppress("UNUSED_PARAMETER") revision: Long) = false
    fun syncSceneNodes(
        @Suppress("UNUSED_PARAMETER") liveSpecs: List<ImageDemandSpec>,
        @Suppress("UNUSED_PARAMETER") revision: Long,
    ) {}
    fun getOrFetch(
        @Suppress("UNUSED_PARAMETER") url: String,
        @Suppress("UNUSED_PARAMETER") reqWidthPx: Int,
        @Suppress("UNUSED_PARAMETER") reqHeightPx: Int,
        @Suppress("UNUSED_PARAMETER") fit: Int = 0,
    ): Bitmap? = null
    fun getUnlessGiven(
        @Suppress("UNUSED_PARAMETER") url: String,
        @Suppress("UNUSED_PARAMETER") reqWidthPx: Int,
        @Suppress("UNUSED_PARAMETER") reqHeightPx: Int,
        @Suppress("UNUSED_PARAMETER") fit: Int,
    ): Bitmap? = null
    fun give(@Suppress("UNUSED_PARAMETER") url: String) {}
    fun takeBack(@Suppress("UNUSED_PARAMETER") url: String) {}
    fun shutdown() {}
}
