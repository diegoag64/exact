package exact.modules.exact_share

import android.net.Uri
import android.webkit.MimeTypeMap
import java.io.File

/** The copies that `showFile` makes. The manifest exports nothing: Android gives the viewer access to one address. */
class ShownFiles : LentFiles() {
    override fun file(uri: Uri): File? {
        val app = context!!
        if (uri.scheme != "content" || uri.authority != "${app.packageName}.exact-show") return null
        val (folder, name) = uri.pathSegments.takeIf { it.size == 2 } ?: return null
        if (!folder.matches(Regex("[0-9a-f-]{36}")) || '/' in name || name == "." || name == "..") return null
        return File(File(File(app.cacheDir, "exact-show"), folder), name).takeIf { it.isFile }
    }

    override fun getType(uri: Uri): String {
        val extension = uri.lastPathSegment.orEmpty().substringAfterLast('.', "").lowercase()
        return MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension) ?: "application/octet-stream"
    }
}
