package exact.android

import java.io.Closeable
import java.io.DataInputStream
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.InetSocketAddress
import java.net.Proxy
import java.net.ServerSocket
import java.net.Socket
import java.net.SocketException
import java.net.URL
import java.util.concurrent.ConcurrentHashMap
import kotlin.concurrent.thread

internal const val APP_HTTP = true

internal object AppHttpNative {
    @JvmStatic external fun install(handle: Long, client: AppHttpClient, waker: AuthFenceWaker)

    /** Whether the session took an answer or a request to a module. */
    @JvmStatic external fun wake(handle: Long, nowMs: Long): Boolean
}

internal fun installAppHttp(handle: Long, waker: AuthFenceWaker) = AppHttpNative.install(handle, AppHttpClient(), waker)

internal fun wakeAppHttp(handle: Long, nowMs: Long): Boolean = AppHttpNative.wake(handle, nowMs)

/** Sends the requests of `exact:http` for one session. */
internal class AppHttpClient {
    private val requests = ConcurrentHashMap<Long, AppHttpRequest>()

    /** The steps of `app_http::Step`. Only the first can run before `Close`, which any thread calls. */
    fun step(step: Int, id: Long, data: ByteArray): ByteArray? {
        when (step) {
            0 -> requests[id] = AppHttpRequest(data)
            1 -> return requests[id]?.head()
            2 -> return requests[id]?.read()
            else -> requests.remove(id)?.close()
        }
        return null
    }
}

/**
 * One request on one connection.
 *
 * The app's grants allowed an address, and `HttpURLConnection` looks the name up again and repeats
 * some requests after a lost connection. It therefore connects through a SOCKS proxy (RFC 1928) of
 * this request, which takes one connection and opens it to that address. TLS still sees the name.
 */
private class AppHttpRequest(data: ByteArray) : Closeable {
    private val address = InetAddress.getByAddress(data.copyOfRange(1, 1 + data[0]))
    private val request = HttpTransport.decodeRequestsFrame(data.copyOfRange(1 + data[0], data.size)).single()
    private val url = URL(request.url)
    private val sockets = ArrayList<Closeable>()
    private var closed = false
    private var body: InputStream? = null

    @Volatile private var refusal: String? = null

    override fun close() = synchronized(sockets) {
        closed = true
        sockets.forEach { runCatching(it::close) }
    }

    private fun <T : Closeable> own(socket: T): T = synchronized(sockets) {
        sockets.add(socket)
        if (closed) {
            socket.close()
            throw IOException("HTTP call cancelled")
        }
        socket
    }

    fun head(): ByteArray = try {
        // HttpURLConnection would send it as POST.
        if (request.method == "GET" && request.body.isNotEmpty()) throw IOException("GET cannot have a body")
        val server = own(ServerSocket(0, 1, InetAddress.getByAddress(byteArrayOf(127, 0, 0, 1))))
        server.soTimeout = TIMEOUT_MS
        thread(name = "exact-http-relay") { relay(server) }
        val connection = url.openConnection(Proxy(Proxy.Type.SOCKS, server.localSocketAddress)) as HttpURLConnection
        connection.requestMethod = request.method
        connection.instanceFollowRedirects = false
        connection.useCaches = false
        connection.connectTimeout = TIMEOUT_MS
        connection.readTimeout = TIMEOUT_MS
        for ((name, value) in request.headers) connection.addRequestProperty(name, value)
        // The platform would keep the connection for a later request.
        connection.setRequestProperty("Connection", "close")
        if (request.body.isNotEmpty() || request.method in setOf("POST", "PUT", "PATCH")) {
            connection.doOutput = true
            connection.setFixedLengthStreamingMode(request.body.size)
            connection.outputStream.use { it.write(request.body) }
        }
        val status = connection.responseCode
        body = connection.errorStream ?: if (status < 400) connection.inputStream else null
        val headers = connection.headerFields.flatMap { (name, values) ->
            // The platform adds its own fields and gives the status line no name.
            if (name == null || name.startsWith("X-Android-")) emptyList() else values.map { name to it }
        }
        // The frame has room for 256 with the status.
        if (headers.size > 255) throw IOException("the response has ${headers.size} headers, more than 255")
        HttpTransport.encodeHeadersFrame(listOf(":status" to "$status") + headers)
    } catch (error: IOException) {
        // The system reports a refused second connection instead of the first one's end.
        val message = refusal ?: if (error is SocketException) "the connection was lost" else error.message
        HttpTransport.encodeHeadersFrame(listOf(":error" to (message ?: "$error")))
    }

    /** The next part of the body, or no bytes at its end. */
    fun read(): ByteArray {
        val part = ByteArray(64 * 1024)
        return part.copyOf(maxOf(0, body?.read(part) ?: 0))
    }

    private fun relay(server: ServerSocket) {
        try {
            val client = own(server.accept())
            server.close()
            val input = DataInputStream(client.getInputStream())
            val output = client.getOutputStream()
            fun skip(count: Int) = input.readFully(ByteArray(count))
            // The greeting names its methods. The request names a destination, which stays unread.
            skip(1)
            skip(input.readUnsignedByte())
            output.write(byteArrayOf(5, 0))
            skip(3)
            val name = when (input.readUnsignedByte()) {
                1 -> 4
                4 -> 16
                else -> input.readUnsignedByte()
            }
            skip(name + 2)
            val upstream = own(Socket(Proxy.NO_PROXY))
            upstream.connect(InetSocketAddress(address, if (url.port < 0) url.defaultPort else url.port), TIMEOUT_MS)
            output.write(byteArrayOf(5, 0, 0, 1, 0, 0, 0, 0, 0, 0))
            thread(name = "exact-http-relay") { copy(client, upstream) }
            copy(upstream, client)
        } catch (error: IOException) {
            refusal = error.message
            close()
        }
    }

    /** Either direction ending ends the connection. */
    private fun copy(from: Socket, to: Socket) {
        runCatching { from.getInputStream().copyTo(to.getOutputStream()) }
        runCatching(from::close)
        runCatching(to::close)
    }

    private companion object {
        const val TIMEOUT_MS = 30_000
    }
}
