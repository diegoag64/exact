package exact.android

import android.content.Intent
import android.os.Looper
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowDialog

private const val FILE = 1
private const val DAY = 2
private const val SIZE = 3

/** `showPicker` from the tail of a scene, in the page that opens the pickers (LLP 1069.002 D4). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [29], application = ExactApplication::class, qualifiers = "w400dp-h800dp-mdpi")
class ShowPickerTest {
    private val controller = Robolectric.buildActivity(ExactActivity::class.java)
    private val page = controller.get().apply { setTheme(android.R.style.Theme_DeviceDefault_Light_NoActionBar) }
    private val scene = page.scene

    init {
        // This window has no native engine. Keep the owner from opening a plan or loading JNI.
        page.owner.close {}
        controller.create().start().resume().visible()
        controller.windowFocusChanged(true)
        for (id in FILE..SIZE) {
            scene.nodes[id] = SceneNode(id).apply {
                kind = KIND_BUTTON
                flags = FLAG_PRESSABLE
                y = 100f * id
                width = 200f
                height = 48f
            }
        }
        scene.roots = intArrayOf(FILE, DAY, SIZE)
        scene.readFileInput(scene.nodes.getValue(FILE), ByteBuffer.allocate(4))
        scene.pickers[DAY] = PickerValue("2026-02-03", null, null)
        scene.selects[SIZE] = Choices(listOf(Choice(1, "Small", "s", true)), 0)
        settle()
    }

    @After fun close() {
        scene.dismissMenu()
        scene.dismissPicker()
        if (!page.isDestroyed) controller.pause().stop().destroy()
    }

    private fun settle() = shadowOf(Looper.getMainLooper()).idle()

    /** Applies a scene that changes no node, and asks for the picker of [input]. */
    private fun ask(input: Int) {
        val delta = ByteBuffer.allocate(256).order(ByteOrder.LITTLE_ENDIAN)
        delta.putLong(scene.revision + 1).putInt(scene.generation).put(0)
        delta.putInt(scene.roots.size)
        scene.roots.forEach(delta::putInt)
        // Counts for removals, renewals, nodes, gestures, removed gestures, styles and reorders.
        repeat(7) { delta.putInt(0) }
        delta.putInt(0x45585350).putInt(1).putInt(input)
        // The page also reads the lists that keep their place. There are none.
        delta.putInt(0x504c5845).putInt(0)
        scene.applyDelta(delta.array().copyOf(delta.position()))
    }

    private fun files(): Intent? = shadowOf(page).nextStartedActivityForResult?.intent
    private fun dialogs() = ShadowDialog.getShownDialogs().count { it.isShowing }

    @Test fun aSceneOpensThePickerOfEachInput() {
        ask(FILE)
        assertNull("the scene is not applied yet", files())
        settle()
        assertEquals(Intent.ACTION_OPEN_DOCUMENT, files()?.action)
        ask(DAY)
        settle()
        assertEquals(1, dialogs())
        scene.dismissPicker()
        ask(SIZE)
        settle()
        assertTrue(scene.openMenu != null)
    }

    @Test fun anInputThatTookTheIdOfTheNamedOneStaysClosed() {
        for (input in FILE..SIZE) {
            ask(input)
            scene.nodes.getValue(input).generation++
            scene.fileInputs[FILE] = FileInput(scene.nodes.getValue(FILE).generation, "", false, "Choose file")
            settle()
        }
        assertNull(files())
        assertEquals(0, dialogs())
        assertNull(scene.openMenu)
    }

    @Test fun aPageThatIsGoneOpensNothing() {
        ask(FILE)
        ask(DAY)
        controller.pause().stop().destroy()
        settle()
        assertNull(files())
        assertEquals(0, dialogs())
    }
}
