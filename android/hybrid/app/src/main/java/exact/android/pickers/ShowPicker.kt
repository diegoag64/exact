package exact.android

private const val EXSP = 0x45585350

internal const val SHOW_PICKER = true

/** Opens the inputs in the optional `EXSP` tail of `android/hybrid/src/pickers.rs` once their scene is applied. */
internal fun ExactActivity.readShowPicker() {
    val earlier = scene.videoTailHook
    scene.videoTailHook = { buf ->
        earlier?.invoke(buf)
        if (buf.remaining() >= 8 && buf.getInt(buf.position()) == EXSP) {
            buf.int
            val count = buf.int
            check(count in 1..buf.remaining() / 4) { "Invalid picker count" }
            // Another scene, or the end of the page, can come before the post runs.
            val inputs = List(count) { buf.int }.mapNotNull { id -> scene.nodeById(id)?.let { id to it.generation } }
            canvasView.post {
                if (activityDestroyed) return@post
                for ((id, generation) in inputs) openPicker(scene.revision, id, generation)
            }
        }
    }
}
