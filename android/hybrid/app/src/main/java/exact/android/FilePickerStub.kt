@file:Suppress("UNUSED_PARAMETER")
package exact.android

import java.nio.ByteBuffer

internal const val FILE_INPUTS = false
typealias FileInputHost = SelectHost
typealias FileInputActivity = LaunchQueueActivity

internal fun SceneState.readFileInput(node: SceneNode, buf: ByteBuffer) {}
internal fun SceneState.isFileInput(id: Int) = false
internal fun SceneState.clearFileInputs() {}
internal fun SceneState.reconcileFileInputs() {}
internal fun ExactActivity.chooseFiles(id: Int, generation: Int) = false
