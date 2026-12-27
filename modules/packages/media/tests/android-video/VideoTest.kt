package exact.modules.exact_media

import android.app.Activity
import android.hardware.camera2.CameraManager
import android.media.MediaCodecList
import android.media.MediaRecorder
import android.util.Range
import android.util.Size
import exact.android.ExactModuleContext
import exact.android.ExactPermissionDenied
import exact.android.app.Answer
import exact.android.app.Arguments
import exact.android.app.GeneratedLocalCalls
import java.io.File
import java.util.concurrent.atomic.AtomicReference
import kotlin.coroutines.Continuation
import kotlin.coroutines.EmptyCoroutineContext
import kotlin.coroutines.startCoroutine
import kotlin.math.abs

private const val CAMERA = "android.permission.CAMERA"
private const val SOUND = "android.permission.RECORD_AUDIO"
private const val ID = "local/@exact/media"

private fun <T> same(found: T, expected: T, what: String) = check(found == expected) { "$what: $found, not $expected" }

private fun choices() {
    val offered = listOf(Range(15, 30), Range(30, 30), Range(24, 24), Range(7, 60), Range(60, 60))
    val sizes = listOf(Size(1920, 1080), Size(1280, 960), Size(1280, 720), Size(640, 480), Size(176, 144))
    fun nearest(ranges: List<Range<Int>>, rate: Double, size: Size = Size(640, 480)) =
        nearest(ranges, sizes, MovieWish(false, size, rate, 1)) { _, _ -> true }
    for ((asked, range) in listOf(
        60.0 to Range(60, 60), 30.0 to Range(30, 30), 29.97 to Range(30, 30), 25.0 to Range(24, 24),
        240.0 to Range(60, 60), 0.0 to Range(24, 24),
    )) same(nearest(offered, asked)?.first, range, "the range for $asked")
    same(nearest(offered.dropLast(1), 60.0)?.first, Range(7, 60), "the range that only ends at the rate")
    same(nearest(offered.take(2), 60.0)?.first, Range(30, 30), "the range of a slower camera")

    for ((asked, size) in listOf(
        pictureSize(null, null) to Size(640, 480),
        pictureSize(1280, 720) to Size(1280, 720),
        pictureSize(720, 1280) to Size(1280, 720),
        pictureSize(1300, 700) to Size(1280, 720),
        pictureSize(null, 480) to Size(640, 480),
        pictureSize(Long.MAX_VALUE, 1) to Size(1920, 1080),
    )) same(nearest(offered, 30.0, asked)?.second, size, "the size for $asked")
}

private class Clip(val width: Long?, val height: Long?, val rate: Double?, val bytes: Long?, val path: String?, val lasts: Long)

private class App {
    val activity = Activity()
    val context = ExactModuleContext(androidContext = activity)
    val calls = GeneratedLocalCalls()
    val asked = mutableListOf<String>()
    var answer = true
    val recorder get() = MediaRecorder.last
    val camera get() = checkNotNull(CameraManager.last)
    val files get() = File(activity.cacheDir, "tmp").list().orEmpty().size

    init {
        context.permission = { name ->
            asked.add(name)
            if (answer) activity.granted.add(name)
            answer
        }
    }

    fun call(name: String, arguments: ByteArray = byteArrayOf(6, 0, 0, 0, 0)): () -> Result<ByteArray>? {
        val reply = AtomicReference<Result<ByteArray>?>()
        suspend { calls.invoke(context, ID, name, arguments) { _, _, _, _ -> error("view") } }
            .startCoroutine(Continuation(EmptyCoroutineContext, reply::set))
        return reply::get
    }

    fun start(
        facing: String? = null, width: Double? = null, height: Double? = null, rate: Double? = null, lasts: Double? = null,
    ) = call(
        "startVideoRecording",
        Answer().run {
            list(listOf(Unit), 1) {
                record(5) {
                    option(facing, ::text)
                    option(rate, ::number)
                    option(height, ::number)
                    option(lasts, ::number)
                    option(width, ::number)
                }
            }
            finish()
        },
    )

    fun stop(): Result<Clip> = checkNotNull(call("stopVideoRecording")()) { "stop did not answer" }.map {
        val args = Arguments(it)
        args.record(7) {
            val lasts = args.integer()
            check(!args.boolean()) { "the file is not fragmented" }
            val rate = args.option(args::number)
            val height = args.option(args::integer)
            val path = args.option(args::text)
            val bytes = args.option(args::integer)
            Clip(args.option(args::integer), height, rate, bytes, path, lasts)
        }.also { args.end() }
    }

    /** The recording ended by itself, and its file waits for the app. */
    fun keeps(why: String) {
        check(recorder.state == "released" && camera.closed && activity.watchers.isEmpty()) { "$why did not end the recording" }
        check(start()()?.isFailure == true) { "a new recording took the place of one that nobody collected" }
        val clip = stop().getOrThrow()
        check(File(activity.cacheDir, "tmp/${clip.path?.removePrefix("app:/tmp/")}").length() == clip.bytes) { "$why lost the file" }
    }
}

private fun slowEncoder() {
    val app = App()
    MediaCodecList.fastest = 30
    app.start("environment", 1280.0, 720.0, 60.0)()!!.getOrThrow()
    same(app.recorder.size to app.recorder.rate, (1280 to 720) to 30, "the recorder with a slow encoder")
    same(app.camera.rate, Range(30, 30), "the camera with a slow encoder")
    app.stop().getOrThrow()
    MediaCodecList.fastest = 0
    val why = app.start()()?.exceptionOrNull()?.message.orEmpty()
    check("no encoder" in why) { "the reason without an encoder: $why" }
    MediaCodecList.fastest = 60
}

private fun brokenRecorder() {
    val app = App()
    app.start()()!!.getOrThrow()
    app.recorder.fail()
    same(app.recorder.surface.events, listOf("pictures", "camera closed", "recorder released"), "the end after an error")
    val why = app.stop().exceptionOrNull()?.message.orEmpty()
    check("recorder error 1" in why && app.files == 0) { "the answer after an error: $why" }
    app.start()()!!.getOrThrow()
    app.stop().getOrThrow()
}

private fun distanceSensor() {
    val app = App()
    val cameras = CameraManager.cameras
    CameraManager.cameras = mapOf("9" to CameraManager.depth) + cameras
    app.start("environment")()!!.getOrThrow()
    same(app.camera.id, "0", "the camera beside a distance sensor")
    app.stop().getOrThrow()
    CameraManager.cameras = mapOf("9" to CameraManager.depth)
    val why = app.start("environment")()?.exceptionOrNull()?.message.orEmpty()
    check("lists no size" in why) { "the reason without sizes: $why" }
    CameraManager.cameras = cameras
}

/** Waits for the sound recorder, which has a worker of its own. */
private fun settled(reply: () -> Result<ByteArray>?) {
    val deadline = System.nanoTime() + 20_000_000_000
    while (reply() == null) check(System.nanoTime() < deadline) { "the sound recorder did not answer" }
    reply()!!.getOrThrow()
}

/** The two recorders of an app share its microphone. */
private fun oneMicrophone() {
    val app = App()
    // The worker of the sound recorder keeps a failed test alive until the session closes.
    try {
        app.start()()!!.getOrThrow()
        check(app.call("startAudioRecording")()?.isFailure == true) { "a sound recording started beside a video" }
        app.stop().getOrThrow()
        settled(app.call("startAudioRecording"))
        check(app.start()()?.isFailure == true) { "a video started beside a sound recording" }
        settled(app.call("stopAudioRecording"))
        app.start()()!!.getOrThrow()
        app.stop().getOrThrow()
    } finally {
        app.calls.close()
    }
}

fun main() {
    choices()
    val app = App()
    check(app.calls.presentation(ID, "startVideoRecording") == setOf(CAMERA, SOUND)) { "the call cannot ask for its permissions" }

    app.answer = false
    check(app.start()()?.exceptionOrNull() is ExactPermissionDenied) { "a refusal has no code" }
    same(app.asked, listOf(CAMERA), "the questions after a refusal")
    check(CameraManager.last == null && app.stop().isFailure) { "a refused recording ran" }
    app.answer = true
    app.asked.clear()
    app.start("environment", 1280.0, 720.0, 60.0, 5000.0)()!!.getOrThrow()
    same(app.asked, listOf(CAMERA, SOUND), "the questions")
    same(app.camera.id to app.camera.rate, "0" to Range(60, 60), "the camera and its rate")
    val asked = app.recorder
    same(listOf(asked.rate, asked.turn, asked.longest), listOf(60, 90, 5000), "the recorder's rate, turn and length")
    check(app.start()()?.isFailure == true) { "two recordings ran" }
    asked.inform(MediaRecorder.MEDIA_RECORDER_INFO_MAX_DURATION_REACHED)
    check(asked.state == "released" && app.camera.closed) { "the length did not end the recording" }
    val clip = app.stop().getOrThrow()
    same(listOf(clip.width, clip.height, clip.bytes, clip.lasts), listOf(720L, 1280L, 4096L, 5020L), "the upright clip")
    check(abs(checkNotNull(clip.rate) - 60.004) < 0.001) { "the rate is not that of the pictures: ${clip.rate}" }
    check(app.stop().isFailure) { "one recording was collected twice" }

    // On its side, the front camera gives a wide picture without a turn.
    app.asked.clear()
    app.activity.windowManager.defaultDisplay.rotation = 1
    app.start(rate = 60.0, lasts = 1e9)()!!.getOrThrow()
    same(app.asked, emptyList(), "the questions with both permissions")
    same(app.camera.id to app.camera.rate, "1" to Range(30, 30), "the camera without options")
    same(listOf(app.recorder.turn, app.recorder.longest), listOf(0, 600_000), "the turn and the longest length")
    app.stop().getOrThrow().let { same(it.width to it.height, 640L to 480L, "the wide clip") }
    same(
        app.recorder.surface.events, listOf("pictures", "camera closed", "recorder stopped", "recorder released"),
        "the order of the end",
    )
    app.start("environment", 1920.0, 1080.0, 60.0)()!!.getOrThrow()
    same(app.recorder.size to app.recorder.rate, (1920 to 1080) to 30, "the nearest pair that the encoder takes")

    app.camera.callback.onDisconnected(app.camera)
    app.keeps("a lost camera")
    app.start()()!!.getOrThrow()
    app.activity.watchers.single().onActivityStopped(app.activity)
    app.keeps("the background")
    app.start()()!!.getOrThrow()
    app.recorder.hear(silenced = false)
    app.recorder.hear(silenced = true)
    app.keeps("a call")
    app.start()()!!.getOrThrow()
    app.recorder.hear(silenced = true)
    check(app.recorder.state == "recording") { "a microphone that is off ended the pictures" }
    app.stop().getOrThrow()

    MediaRecorder.pictures = 1
    app.start()()!!.getOrThrow()
    app.stop().getOrThrow().let { same(it.rate to it.bytes, null to 4096L, "the clip with one picture") }

    slowEncoder()
    brokenRecorder()
    distanceSensor()
    oneMicrophone()

    val before = app.files
    MediaRecorder.pictures = 0
    app.start()()!!.getOrThrow()
    check(app.stop().isFailure && app.files == before) { "a file without a picture stayed" }
    MediaRecorder.pictures = 299
    CameraManager.ready = false
    val opening = app.start()
    check(opening() == null) { "the call returned before the camera was open" }
    check(app.stop().isFailure && opening()?.isFailure == true) { "stop did not end the opening" }
    app.camera.callback.onOpened(app.camera)
    check(app.camera.closed && app.files == before) { "a camera that opened late stayed open" }
    app.context.stopped = true
    CameraManager.ready = true
    check(app.start()()?.isFailure == true && app.files == before) { "a recording started in the background" }
    app.context.stopped = false

    app.start()()!!.getOrThrow()
    app.calls.close()
    check(app.recorder.state == "released" && app.camera.closed && app.files == 0) { "the session left a recording or a file" }
}
