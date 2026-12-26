package exact.android.app

import android.app.Activity
import android.os.Handler
import exact.android.ExactCommand
import exact.android.ExactModuleContext
import exact.android.ExactOperationEntry
import exact.android.LocalCalls
import exact.android.OwnerGate
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine

class GeneratedLocalCalls : ExactOperationEntry {
    override fun presentation(packageId: String, operation: String) = if (operation == "now") null else emptySet<String>()

    override suspend fun invoke(
        context: ExactModuleContext,
        packageId: String,
        operation: String,
        arguments: ByteArray,
        command: ExactCommand,
    ): ByteArray {
        if (operation == "now") return ByteArray(4) {
            if (runCatching { emitSample(context, byteArrayOf(1), false) }.isSuccess) 1 else 0
        }
        // A prompt over the screen, until the person answers or the call ends.
        return suspendCoroutine { reply ->
            var open = true
            fun close(answer: Byte) {
                if (open) reply.resume(byteArrayOf(answer))
                open = false
            }
            context.onStop { close(0) }
            prompts.add { close(1) }
        }
    }
}

private val prompts = CopyOnWriteArrayList<() -> Unit>()

fun main() {
    samples()
    for (answered in listOf(false, true)) presents(answered)
}

/** A prompt ends with the screen that asked, even if its answer is already on the way. */
private fun presents(answered: Boolean) {
    prompts.clear()
    val posts = LinkedBlockingQueue<() -> Unit>()
    val replies = mutableListOf<ByteArray?>()
    fun words(vararg values: Long) = ByteBuffer.allocate(values.size * 8)
        .order(ByteOrder.LITTLE_ENDIAN).also { values.forEach(it::putLong) }.array()
    fun frame(bytes: ByteArray) = ByteBuffer.allocate(4 + bytes.size)
        .order(ByteOrder.LITTLE_ENDIAN).putInt(bytes.size).put(bytes).array()
    val text = byteArrayOf(5, 0, 0, 0) + "guard".toByteArray() + byteArrayOf(3, 0, 0, 0) + "ask".toByteArray()
    val frames = ArrayDeque(listOf(frame(words(7, 1) + text), frame(words(-7, 1)), frame(words(8, 2) + text)))
    val calls = object : LocalCalls(Activity()) {
        override fun take(handle: Long): ByteArray? = frames.removeFirstOrNull()
        override fun complete(handle: Long, id: Long, reply: ByteArray?, now: Long) = replies.add(reply)
    }
    fun drain() = calls.drainCalls(5, OwnerGate(posts::offer), { 5L }, { 100L }, false) {}
    fun land() = checkNotNull(posts.poll(20, TimeUnit.SECONDS)) { "no reply" }.invoke()
    fun awaitPrompts(count: Int) {
        val deadline = System.nanoTime() + 20_000_000_000
        while (prompts.size < count) {
            check(System.nanoTime() < deadline) { "no prompt" }
            Handler.drain()
        }
    }
    try {
        calls.resumeCalls()
        drain()
        awaitPrompts(1)
        if (answered) prompts[0]()
        drain()
        land()
        check(replies.single()!!.isEmpty()) { "an answer reached a screen that had gone" }
        drain()
        awaitPrompts(2)
        prompts[1]()
        while (replies.size < 2) land()
        check(replies[1].contentEquals(byteArrayOf(1))) { "the next prompt did not answer" }
    } finally {
        calls.closeCalls()
    }
}

private fun samples() {
    val posts = LinkedBlockingQueue<() -> Unit>()
    val sequences = mutableListOf<Long>()
    val drains = mutableListOf<Int>()
    var answer: ByteArray? = null
    val calls = object : LocalCalls(Activity()) {
        override fun take(handle: Long): ByteArray = ByteBuffer.allocate(36)
            .order(ByteOrder.LITTLE_ENDIAN)
            .putInt(32).putLong(42).putLong(0)
            .putInt(5).put("scale".toByteArray()).putInt(3).put("now".toByteArray()).array()

        override fun sample(handle: Long, id: Long, sequence: Long, bytes: ByteArray, now: Long): Int {
            sequences.add(sequence)
            return when (sequences.size) {
                2 -> 0
                3 -> -1
                else -> 1
            }
        }

        override fun complete(handle: Long, id: Long, reply: ByteArray?, now: Long): Boolean {
            answer = reply
            return true
        }
    }
    try {
        calls.drainCalls(5, OwnerGate(posts::offer), { 5L }, { 100L }, false) {
            if (answer == null) drains.add(sequences.size)
        }
        // Each sample crosses the owner queue before the provider can send the next.
        repeat(5) { checkNotNull(posts.poll(20, TimeUnit.SECONDS)).invoke() }
        check(answer.contentEquals(byteArrayOf(1, 0, 0, 1)))
        check(sequences == listOf(1L, 2L, 2L, 2L)) { "Sample sequences $sequences" }
        check(drains == listOf(1, 3, 4)) { "Drained after attempts $drains" }
    } finally {
        calls.closeCalls()
    }
}
