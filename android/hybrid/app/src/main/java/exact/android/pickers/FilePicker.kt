package exact.android

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipDescription
import android.content.ContentResolver
import android.content.Intent
import android.net.Uri
import android.os.Process
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import android.widget.Toast
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.util.UUID
import kotlin.concurrent.thread

internal const val FILE_INPUTS = true

/** Local calls take the request codes from 0x4000 on. */
internal const val PICK_FILES = 0x3ff0

/** In the flags of the scene's `FormControl` row. */
private const val MULTIPLE = 32

/** In the `native_events` of `scene/tables/scene.json`. */
internal const val PICKED_INPUT = 19
internal const val PICKED_CHANGE = 20
internal const val FILE_CANCEL = 48
internal const val FILE_ERROR = 73

internal class FileInput(val generation: Int, val accept: String, val multiple: Boolean, var caption: String)

// Only products with a file input add this state to the scene.
open class FileInputHost : SelectHost() {
    internal val fileInputs = HashMap<Int, FileInput>()
}

/** The text of the node arrives as its `accept`, and its button shows the caption instead. */
internal fun SceneState.readFileInput(node: SceneNode, buf: ByteBuffer) {
    val multiple = buf.int and MULTIPLE != 0
    // A whole scene keeps the inputs, so that they keep the names of their files.
    val old = fileInputs[node.id]?.takeIf { it.generation == node.generation }
    fileInputs[node.id] = FileInput(node.generation, node.text, multiple, old?.caption ?: "Choose file")
    nameFileInput(node)
}

private fun SceneState.nameFileInput(node: SceneNode, old: String = "") {
    node.text = fileInputs.getValue(node.id).caption
    if (node.label.isNotEmpty()) node.label = "${node.label.removeSuffix(", $old")}, ${node.text}"
}

internal fun SceneState.isFileInput(id: Int) = id in fileInputs

internal fun SceneState.clearFileInputs() = fileInputs.clear()

internal fun SceneState.reconcileFileInputs() {
    fileInputs.entries.removeIf { (id, input) -> nodes[id]?.generation != input.generation }
}

/** `showPicker` also opens an input with `display: none`, which the scene marks as covered. */
private fun SceneState.canChoose(id: Int, generation: Int): Boolean {
    val node = nodes[id] ?: return false
    return node.generation == generation && !node.isDisabled && !node.inert
}

/** The files that an `accept` lets a person choose. */
internal class FileAccept(accept: String) {
    private val tokens = accept.split(',').map { it.trim().lowercase() }.filter { it.startsWith(".") || '/' in it }
    private val types = tokens.map {
        if (it.startsWith(".")) MimeTypeMap.getSingleton().getMimeTypeFromExtension(it.substring(1)) else it
    }

    /** The system picker takes only MIME types. It offers every file when an extension has none. */
    private val unfiltered = null in types

    fun intent(multiple: Boolean): Intent {
        val offered = if (unfiltered) emptyList() else types.filterNotNull().distinct()
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(offered.singleOrNull() ?: "*/*")
            .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, multiple)
        if (offered.size > 1) intent.putExtra(Intent.EXTRA_MIME_TYPES, offered.toTypedArray())
        return intent
    }

    fun takes(name: String, mime: String) = !unfiltered || tokens.indices.any { i ->
        name.endsWith(tokens[i], ignoreCase = true) || types[i]?.let { ClipDescription.compareMimeTypes(mime, it) } == true
    }
}

/** A provider chooses the name, so this takes the part after any folder, without control characters. */
private fun leaf(name: String?): String {
    val leaf = name.orEmpty().substringAfterLast('/').filterNot(Char::isISOControl).trim()
    // Half a surrogate pair cannot reach the session. Encoding replaces it.
    return if (leaf in setOf("", ".", "..")) "file" else leaf.encodeToByteArray().decodeToString()
}

/** A name for the copy that `app:` URLs can hold. The index keeps two files of one name apart. */
private fun copyName(index: Int, name: String): String {
    val extension = name.substringAfterLast('.', "").take(16)
    val stem = name.removeSuffix(".$extension").take(48)
    val short = if (extension.isEmpty()) stem else "$stem.$extension"
    return "$index-${short.replace(Regex("[%\\\\]"), "_")}".encodeToByteArray().decodeToString()
}

private class PickedFiles(val directory: File, val caption: String, val value: String) {
    fun discard() {
        thread(name = "ExactFiles") { directory.deleteRecursively() }
    }
}

/** Copies every file, or throws and leaves none. [root] is the folder `app:/tmp/picked`. */
private fun ContentResolver.copyFiles(files: List<Uri>, accept: FileAccept, root: File): PickedFiles {
    val process = "${Process.myPid()}-"
    // What a process left that Android ended before its window closed.
    root.listFiles()?.forEach { if (!it.name.startsWith(process)) it.deleteRecursively() }
    val directory = File(root, process + UUID.randomUUID())
    try {
        if (!directory.mkdirs()) throw IOException("Cannot make a folder for the files")
        val names = ArrayList<String>()
        val fields = files.flatMapIndexed { index, uri ->
            // Another app can answer the intent. A `file:` URI could name the app's own files.
            if (uri.scheme != ContentResolver.SCHEME_CONTENT) throw IOException("The file has no provider")
            val shown = query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { row ->
                if (row.moveToFirst()) row.getString(0) else null
            }
            val name = leaf(shown).also(names::add)
            val mime = getType(uri)?.ifEmpty { null } ?: "application/octet-stream"
            if (!accept.takes(name, mime)) throw IOException("The input does not take this file")
            val copy = File(directory, copyName(index, name))
            val input = openInputStream(uri) ?: throw IOException("The provider has no file")
            val size = input.use { from -> copy.outputStream().use { from.copyTo(it) } }
            listOf("app:/tmp/picked/${directory.name}/${copy.name}", name, mime, size.toString())
        }
        return PickedFiles(directory, names.singleOrNull() ?: "${names.size} files", fields.joinToString("\u0000"))
    } catch (failure: Throwable) {
        directory.deleteRecursively()
        throw failure
    }
}

internal class FileRequest(val node: Int, val generation: Int, val accept: FileAccept, val multiple: Boolean)

/**
 * Opens the system picker for one file input at a time, and delivers copies of the chosen files.
 * [send] says whether an action took one of the events.
 */
internal class FilePicker(
    private val activity: Activity,
    private val scene: SceneState,
    private val renamed: () -> Unit,
    private val send: (FileRequest, events: List<Int>, value: String, taken: (Boolean) -> Unit) -> Unit,
) {
    /** From the press until its files are copied. */
    private var request: FileRequest? = null
    private val delivered = ArrayList<PickedFiles>()

    /** Whether [id] is a file input, whose press this handled. */
    fun open(id: Int, generation: Int): Boolean {
        val input = scene.fileInputs[id] ?: return false
        if (request != null || !scene.canChoose(id, generation)) return true
        val next = FileRequest(id, generation, FileAccept(input.accept), input.multiple)
        request = next
        try {
            activity.startActivityForResult(next.accept.intent(next.multiple), PICK_FILES)
        } catch (_: ActivityNotFoundException) {
            request = null
            fail(next)
        }
        return true
    }

    fun answer(resultCode: Int, data: Intent?) {
        val asked = request ?: return
        val clip = data?.clipData
        val files = when {
            resultCode != Activity.RESULT_OK -> emptyList()
            clip != null -> (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
            else -> listOfNotNull(data?.data)
        }
        if (files.isEmpty()) {
            request = null
            return send(asked, listOf(FILE_CANCEL), "") {}
        }
        if (files.size > 1 && !asked.multiple) {
            request = null
            return fail(asked)
        }
        val resolver = activity.applicationContext.contentResolver
        val root = File(activity.cacheDir, "tmp/picked")
        thread(name = "ExactFiles") {
            val copied = runCatching { resolver.copyFiles(files, asked.accept, root) }
            activity.runOnUiThread { deliver(asked, copied.getOrNull()) }
        }
    }

    /** The page is gone, and with it the place for an answer and the use of the copies. */
    fun close() {
        request = null
        delivered.forEach { it.discard() }
        delivered.clear()
    }

    private fun deliver(asked: FileRequest, files: PickedFiles?) {
        if (request !== asked) {
            files?.discard()
            return
        }
        request = null
        if (files == null) return fail(asked)
        send(asked, listOf(PICKED_INPUT, PICKED_CHANGE), files.value) { taken ->
            if (!taken || activity.isDestroyed) return@send files.discard()
            delivered.add(files)
            rename(asked, files.caption)
        }
    }

    private fun rename(asked: FileRequest, caption: String) {
        val node = scene.nodes[asked.node] ?: return
        val input = scene.fileInputs[asked.node]?.takeIf { it.generation == asked.generation } ?: return
        val old = input.caption
        input.caption = caption
        scene.nameFileInput(node, old)
        scene.markEnclosingRowDirty(node.id)
        renamed()
    }

    private fun fail(asked: FileRequest) = send(asked, listOf(FILE_ERROR), "") { taken ->
        if (!taken && scene.canChoose(asked.node, asked.generation)) {
            Toast.makeText(activity, "The file could not be opened.", Toast.LENGTH_LONG).show()
        }
    }
}

open class FileInputActivity : LaunchQueueActivity() {
    internal var filePicker: FilePicker? = null

    /** An activity that Android made again has no request, and ignores the answer to an earlier one. */
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (requestCode != PICK_FILES) return super.onActivityResult(requestCode, resultCode, data)
        filePicker?.answer(resultCode, data)
    }

    override fun onDestroy() {
        filePicker?.close()
        super.onDestroy()
    }
}

internal fun ExactActivity.chooseFiles(id: Int, generation: Int): Boolean {
    val redraw = {
        canvasView.invalidate()
        dialogHost.invalidateCanvases()
    }
    val picker = filePicker ?: FilePicker(this, scene, redraw) { asked, events, value, taken ->
        val revision = scene.revision
        owner.execute {
            val h = sessionHandle
            var accepted = false
            if (h != 0L) {
                for (event in events) {
                    accepted = Native.nativeEvent(h, revision, asked.node, asked.generation, event, value, nowMs()) || accepted
                }
                drainOwner()
            }
            runOnUiThread { taken(accepted) }
        }
    }.also { filePicker = it }
    return picker.open(id, generation)
}
