package exact.android

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ContentProvider
import android.content.ContentValues
import android.content.Intent
import android.content.pm.ProviderInfo
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri
import android.provider.OpenableColumns
import java.io.File
import java.io.FileNotFoundException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.TimeUnit.SECONDS
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowToast

private const val FILES = "exact.test.files"
private const val INPUT = 1
private const val GENERATION = 7

/** Each file has the last part of its URI as its key, and any name that the provider likes. */
class Files : ContentProvider() {
    val names = mutableMapOf<String, String?>()

    fun add(key: String, name: String?, text: String = key): Uri {
        names[key] = name
        val uri = Uri.parse("content://$FILES/$key")
        // Without a file descriptor, whose shadow `DocumentsTest` replaces in the same process.
        shadowOf(context!!.contentResolver).registerInputStreamSupplier(uri) {
            if (key == "broken") throw FileNotFoundException(key)
            text.byteInputStream()
        }
        return uri
    }

    override fun onCreate() = true
    override fun query(uri: Uri, columns: Array<String>?, where: String?, values: Array<String>?, order: String?): Cursor =
        MatrixCursor(arrayOf(OpenableColumns.DISPLAY_NAME)).apply { addRow(arrayOf(names[uri.lastPathSegment])) }

    override fun getType(uri: Uri) = if (uri.lastPathSegment!!.startsWith("png")) "image/png" else null
    override fun insert(uri: Uri, values: ContentValues?) = null
    override fun update(uri: Uri, values: ContentValues?, where: String?, args: Array<String>?) = 0
    override fun delete(uri: Uri, where: String?, args: Array<String>?) = 0
}

/** The system picker of a file input, from its intent to the copies that an app gets (LLP 1069.002 D4). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29, 36], manifest = Config.NONE)
class FilePickerTest {
    private val controller = Robolectric.buildActivity(Activity::class.java).setup()
    private val activity = controller.get()
    private val provider = Robolectric.buildContentProvider(Files::class.java)
        .create(ProviderInfo().apply { authority = FILES; grantUriPermissions = true }).get()
    private val scene = SceneState()
    private val copies = File(activity.cacheDir, "tmp/picked")
    private var takes = true
    private var redrawn = 0
    private val sent = mutableListOf<Pair<List<Int>, String>>()
    private val picker = FilePicker(activity, scene, { redrawn++ }) { asked, events, value, taken ->
        assertEquals(INPUT to GENERATION, asked.node to asked.generation)
        sent += events to value
        taken(takes && scene.nodes[INPUT]?.generation == asked.generation)
    }

    init {
        mount("")
    }

    @After fun close() {
        copies.deleteRecursively()
        controller.pause().stop().destroy()
    }

    /** What a scene with the input does to the state. */
    private fun mount(accept: String, multiple: Boolean = false, generation: Int = GENERATION) {
        val node = SceneNode(INPUT).apply {
            kind = KIND_BUTTON
            flags = FLAG_PRESSABLE
            this.generation = generation
            text = accept
            label = "Import"
        }
        scene.nodes[INPUT] = node
        val flags = ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(if (multiple) 32 else 0)
        scene.readFileInput(node, flags.flip() as ByteBuffer)
        scene.reconcileFileInputs()
    }

    private fun open(accept: String, multiple: Boolean = false): Intent {
        mount(accept, multiple)
        assertTrue(picker.open(INPUT, GENERATION))
        return checkNotNull(shadowOf(activity).nextStartedActivityForResult).also {
            assertEquals(PICK_FILES, it.requestCode)
        }.intent
    }

    /** Answers the open picker, and waits for the copies. */
    private fun choose(vararg files: Uri) {
        val before = Thread.getAllStackTraces().keys
        val data = Intent()
        if (files.size == 1) data.data = files[0] else {
            data.clipData = ClipData("files", arrayOf("*/*"), ClipData.Item(files[0])).apply {
                for (file in files.drop(1)) addItem(ClipData.Item(file))
            }
        }
        picker.answer(Activity.RESULT_OK, data)
        settle(before)
    }

    /** The copy and the removal of copies each run on a thread. */
    private fun settle(before: Set<Thread> = emptySet()) = repeat(2) {
        for (thread in Thread.getAllStackTraces().keys - before) {
            if (thread.name == "ExactFiles") thread.join(SECONDS.toMillis(30))
        }
        shadowOf(activity.mainLooper).idle()
    }

    private fun left() = copies.walk().filter { it.isFile }.count()

    /** The path, name, type and size of each file in the last delivery. */
    private fun delivered(): List<List<String>> {
        assertEquals(listOf(PICKED_INPUT, PICKED_CHANGE), sent.last().first)
        return sent.last().second.split('\u0000').chunked(4)
    }

    private fun copy(path: String) = File(activity.cacheDir, path.removePrefix("app:/")).canonicalFile

    @Test fun theIntentOffersWhatTheInputTakes() {
        shadowOf(android.webkit.MimeTypeMap.getSingleton()).addExtensionMimeTypeMapping("epub", "application/epub+zip")
        val several = open(".epub,image/*", multiple = true)
        assertEquals(Intent.ACTION_OPEN_DOCUMENT, several.action)
        assertEquals(setOf(Intent.CATEGORY_OPENABLE), several.categories)
        assertEquals("*/*", several.type)
        assertArrayEquals(arrayOf("application/epub+zip", "image/*"), several.getStringArrayExtra(Intent.EXTRA_MIME_TYPES))
        assertTrue(several.getBooleanExtra(Intent.EXTRA_ALLOW_MULTIPLE, false))
        picker.close()
        for ((accept, type) in listOf(" .EPUB " to "application/epub+zip", "" to "*/*", "image/*,.unheard" to "*/*")) {
            val one = open(accept)
            assertEquals(type, one.type)
            assertNull(accept, one.getStringArrayExtra(Intent.EXTRA_MIME_TYPES))
            assertFalse(one.getBooleanExtra(Intent.EXTRA_ALLOW_MULTIPLE, true))
            picker.close()
        }
    }

    @Test fun filesOfOneNameKeepTheirOwnCopies() {
        open("", multiple = true)
        choose(provider.add("png1", "note.txt", "one"), provider.add("b", "note.txt", "three"))
        val (one, two) = delivered()
        assertEquals(listOf("note.txt", "image/png", "3"), one.drop(1))
        assertEquals(listOf("note.txt", "application/octet-stream", "5"), two.drop(1))
        assertEquals(listOf("one", "three"), listOf(one, two).map { copy(it[0]).readText() })
        assertEquals("2 files", scene.nodes.getValue(INPUT).text)
        assertEquals("Import, 2 files", scene.nodes.getValue(INPUT).label)
        assertEquals(1, redrawn)
        // Another scene with this input keeps its words, and a replacement does not.
        mount(".zip")
        assertEquals("Import, 2 files", scene.nodes.getValue(INPUT).label)
        mount("", generation = 8)
        assertEquals("Import, Choose file", scene.nodes.getValue(INPUT).label)
    }

    @Test fun aProviderCannotNameAPlaceOutsideTheFolder() {
        val names = listOf("../../../files/data/keys", "..", "", null, "a\u0000b\n.txt", "50% \\ off.txt", "é".repeat(300) + ".png")
        open("", multiple = true)
        choose(*names.mapIndexed { i, name -> provider.add("f$i", name) }.toTypedArray())
        val files = delivered()
        assertEquals(listOf("keys", "file", "file", "file", "ab.txt", "50% \\ off.txt", names.last()), files.map { it[1] })
        val folder = copy(files[0][0]).parentFile!!
        assertEquals(copies.canonicalFile, folder.parentFile)
        for (file in files) {
            assertEquals(folder, copy(file[0]).parentFile)
            assertTrue(copy(file[0]).isFile)
            assertNotNull(file[0], exact.android.images.AppFiles.forApp(activity.filesDir, activity.cacheDir).path(file[0]))
        }
        assertEquals("app:/tmp/picked/${folder.name}/0-keys", files[0][0])
    }

    @Test fun aCancelAndAFailureEachSendTheirOwnEvent() {
        open("")
        picker.answer(Activity.RESULT_CANCELED, null)
        open(".unheard")
        choose(provider.add("a", "Notes.UNHEARD"))
        assertEquals(listOf(listOf(FILE_CANCEL), listOf(PICKED_INPUT, PICKED_CHANGE)), sent.map { it.first })
        assertEquals("Notes.UNHEARD", scene.nodes.getValue(INPUT).text)

        // The whole choice fails with one of its files, and the button keeps its words.
        val good = provider.add("good", "good.unheard")
        val own = File(activity.cacheDir, "own.unheard").apply { writeText("a") }
        val refused = listOf(provider.add("text", "plain.txt"), provider.add("broken", "a.unheard"), Uri.fromFile(own))
        for (bad in refused) {
            open(".unheard", multiple = true)
            choose(good, bad)
            assertEquals("$bad", listOf(FILE_ERROR) to "", sent.last())
        }
        assertEquals("Notes.UNHEARD", scene.nodes.getValue(INPUT).text)
        assertEquals(1, left())
        assertNull(ShadowToast.getLatestToast())
        takes = false
        open(".unheard")
        choose(refused[0])
        assertEquals("The file could not be opened.", ShadowToast.getTextOfLatestToast())
    }

    @Test fun copiesLastUntilTheWindowClosesOrTheNextProcess() {
        val old = File(copies, "old").apply { mkdirs() }
        val file = provider.add("a", "a.txt")
        repeat(2) {
            open("")
            choose(file)
        }
        assertFalse(old.exists())
        assertEquals(2, left())
        picker.close()
        settle()
        assertNull(copies.listFiles()?.firstOrNull())
    }

    @Test fun aLateAnswerLeavesNoFile() {
        val file = provider.add("a", "a.txt")
        for (leave in listOf<() -> Unit>({ scene.nodes.remove(INPUT); scene.reconcileFileInputs() }, { mount("", generation = 8) }, picker::close)) {
            open("")
            leave()
            choose(file)
            assertEquals(0, left())
            assertNull(copies.listFiles()?.firstOrNull())
        }
        // The page can also close while its files are copied.
        open("")
        val before = Thread.getAllStackTraces().keys
        picker.answer(Activity.RESULT_OK, Intent().setData(file))
        picker.close()
        settle(before)
        assertNull(copies.listFiles()?.firstOrNull())
        // Android made the activity again, so nothing asked for this answer.
        val sentBefore = sent.size
        FilePicker(activity, scene, {}) { _, _, _, _ -> error("no request") }.answer(Activity.RESULT_OK, Intent().setData(file))
        assertEquals(sentBefore, sent.size)
    }

    @Test fun aPageThatEndsWhileAnActionRunsLeavesNoFile() {
        lateinit var answered: (Boolean) -> Unit
        val page = Robolectric.buildActivity(Activity::class.java).setup()
        val slow = FilePicker(page.get(), scene, {}) { _, _, _, taken -> answered = taken }
        slow.open(INPUT, GENERATION)
        val before = Thread.getAllStackTraces().keys
        slow.answer(Activity.RESULT_OK, Intent().setData(provider.add("a", "a.txt")))
        settle(before)
        assertEquals(1, left())
        page.pause().stop().destroy()
        slow.close()
        answered(true)
        settle(before)
        assertEquals(0, left())
    }

    @Test fun onePickerOpensForAnInputThatCanTakeFiles() {
        assertFalse(picker.open(2, GENERATION))
        for (block in listOf<(SceneNode) -> Unit>({ it.flags = FLAG_DISABLED }, { it.inert = true }, { it.generation++ })) {
            mount("")
            block(scene.nodes.getValue(INPUT))
            assertTrue(picker.open(INPUT, GENERATION))
            assertNull(shadowOf(activity).nextStartedActivityForResult)
        }
        // Covered, as the scene marks an input with `display: none`.
        mount("")
        scene.nodes.getValue(INPUT).flags = FLAG_COVERED
        assertTrue(picker.open(INPUT, GENERATION))
        assertNotNull(shadowOf(activity).nextStartedActivityForResult)
        assertTrue(picker.open(INPUT, GENERATION))
        assertNull(shadowOf(activity).nextStartedActivityForResult)
    }

    @Test fun aPhoneWithoutAPickerReportsAFailure() {
        val bare = object : Activity() {
            override fun startActivityForResult(intent: Intent, code: Int) = throw ActivityNotFoundException()
        }
        val events = mutableListOf<List<Int>>()
        val none = FilePicker(bare, scene, {}) { _, sent, _, taken -> events += sent; taken(true) }
        repeat(2) { assertTrue(none.open(INPUT, GENERATION)) }
        assertEquals(listOf(listOf(FILE_ERROR), listOf(FILE_ERROR)), events)
    }
}
