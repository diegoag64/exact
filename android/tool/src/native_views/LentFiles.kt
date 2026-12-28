package exact.modules.exact_share

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException

/** Copies of files that another app may read at an address that Android granted to it. */
abstract class LentFiles : ContentProvider() {
    /** The copy at [uri], or null for any other address. */
    protected abstract fun file(uri: Uri): File?

    override fun onCreate() = true

    override fun openFile(uri: Uri, mode: String): ParcelFileDescriptor {
        if (mode != "r") throw SecurityException("The file is read-only")
        return ParcelFileDescriptor.open(file(uri) ?: throw FileNotFoundException(), ParcelFileDescriptor.MODE_READ_ONLY)
    }

    override fun query(
        uri: Uri, projection: Array<String>?, selection: String?, selectionArgs: Array<String>?, sortOrder: String?,
    ): Cursor {
        val supported = arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE)
        val columns = projection?.filter { it in supported }?.toTypedArray() ?: supported
        val cursor = MatrixCursor(columns)
        val file = file(uri) ?: return cursor
        if (columns.isNotEmpty()) {
            cursor.addRow(columns.map { if (it == OpenableColumns.SIZE) file.length() else file.name })
        }
        return cursor
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? = throw UnsupportedOperationException()
    override fun update(uri: Uri, values: ContentValues?, where: String?, args: Array<String>?): Int =
        throw UnsupportedOperationException()
    override fun delete(uri: Uri, where: String?, args: Array<String>?): Int = throw UnsupportedOperationException()
}
