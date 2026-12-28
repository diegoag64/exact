package exact.modules.exact_share

import android.net.Uri
import java.io.File

/** The manifest exports nothing: Android gives the chosen app access to one address. */
class SharedPngs : LentFiles() {
    override fun file(uri: Uri): File? {
        val app = context!!
        if (uri.scheme != "content" || uri.authority != "${app.packageName}.exact-share") return null
        val name = uri.pathSegments.singleOrNull() ?: return null
        if (!name.matches(Regex("[0-9a-f-]{36}\\.png"))) return null
        val file = File(File(app.cacheDir, "exact-share"), name)
        if (!file.isFile || kotlin.math.abs(System.currentTimeMillis() - file.lastModified()) >= 3_600_000L) return null
        return file
    }

    override fun getType(uri: Uri) = "image/png"
}
