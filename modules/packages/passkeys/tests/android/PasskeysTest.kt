package exact.android

import android.app.Activity
import android.credentials.CreateCredentialException
import android.credentials.CreateCredentialResponse
import android.credentials.Credential
import android.credentials.GetCredentialException
import android.credentials.GetCredentialResponse
import android.os.Build
import android.os.Bundle
import exact.android.app.Answer
import exact.android.app.Arguments
import exact.android.app.GeneratedLocalCalls
import kotlin.coroutines.*

internal typealias CommandTargets = Map<Pair<String, String>, Pair<Any, (String, Map<String, Any?>) -> Unit>>

internal interface OwnerGate {
    fun post(block: Runnable): Boolean
}

private const val ID = "local/@exact/passkeys"
private const val FORMAT = "androidx.credentials"
private const val DOM = "$FORMAT.TYPE_CREATE_PUBLIC_KEY_CREDENTIAL_DOM_EXCEPTION/$FORMAT.TYPE"

// WebAuthn Level 3, 16.17.1.1: the inputs and the first output of its prf example, in base64url.
private const val INPUTS = """{"first":"AQIDBA","second":"BQYHCA"}"""
private const val DERIVED = "xBcumC6Ql8OabAy3IMs3W5Lj_K0VSmPkOpPxCWseGXM"
private const val OTHER = "e02eZ9lPp0UdkF4vGRO4-NxlhWBkL1FCmsmb1tTfRyE"

private const val NEW = """"challenge":"AMMP","rp":{"id":"example.org","name":"Example"},"pubKeyCredParams":[],"user":{"id":"AQID","name":"ada@example.org","displayName":"Ada"}"""
private const val KNOWN = """"challenge":"OcDn","rpId":"example.org""""

private class Session(val android: Activity = Activity()) {
    val calls = GeneratedLocalCalls()
    val context = ExactModuleContext(androidContext = android)
    val manager get() = checkNotNull(android.credentials)
    val replies = mutableListOf<Result<ByteArray>>()

    fun send(operation: String, options: String? = null) = apply {
        val arguments = Answer().apply {
            list(listOfNotNull(options), 1) { record(1) { text(it) } }
        }.finish()
        val invoke = suspend { calls.invoke(context, ID, operation, arguments) { _, _, _, _ -> error("view") } }
        invoke.startCoroutine(Continuation(EmptyCoroutineContext) { replies.add(it) })
    }

    fun reply(): Result<ByteArray> = replies.single()
    fun result(): Ended = read(reply().getOrThrow())
}

private data class Ended(val status: String, val credential: String?, val message: String?, val prf: Prf?)
private data class Prf(val enabled: Boolean, val first: String?, val second: String?)

private fun read(bytes: ByteArray) = Arguments(bytes).run {
    record(4) {
        val credential = option(::text)
        val message = option(::text)
        val prf = option { record(3) { Prf(boolean(), option(::text), option(::text)) } }
        Ended(text(), credential, message, prf)
    }
}

private fun data(kind: String, json: String) = Bundle().apply { putString("$FORMAT.BUNDLE_KEY_${kind}_RESPONSE_JSON", json) }
private fun credential(prf: String) = """{"id":"AQID","type":"public-key","response":{"signature":"Bw"},"clientExtensionResults":{"credProps":{"rk":true},"prf":$prf}}"""
private fun created(prf: String) = CreateCredentialResponse(data("REGISTRATION", credential(prf)))
private fun signed(prf: String) = GetCredentialResponse(Credential(data("AUTHENTICATION", credential(prf))))

private fun requests() {
    val options = """{$NEW,"extensions":{"prf":{"eval":$INPUTS}}}"""
    val made = Session().send("create", options)
    val request = checkNotNull(made.manager.created)
    val subtype = "$FORMAT.BUNDLE_VALUE_SUBTYPE_CREATE_PUBLIC_KEY_CREDENTIAL_REQUEST"
    check(request.type == "$FORMAT.TYPE_PUBLIC_KEY_CREDENTIAL" && request.named)
    check(request.query.values == mapOf<String, Any?>("$FORMAT.BUNDLE_KEY_REQUEST_JSON" to options, "$FORMAT.BUNDLE_KEY_SUBTYPE" to subtype))
    val shown = request.data.values["$FORMAT.BUNDLE_KEY_REQUEST_DISPLAY_INFO"] as Bundle
    check(shown.values == mapOf<String, Any?>("$FORMAT.BUNDLE_KEY_USER_DISPLAY_NAME" to "Ada", "$FORMAT.BUNDLE_KEY_USER_ID" to "ada@example.org"))
    check(request.data.getString("$FORMAT.BUNDLE_KEY_REQUEST_JSON") == options && made.replies.isEmpty())

    // The full name is optional, as in the library.
    for (more in listOf("", ""","displayName":null""")) {
        val plain = Session().send("create", "{$NEW}".replace(""","displayName":"Ada"""", more))
        val names = plain.manager.created!!.data.values["$FORMAT.BUNDLE_KEY_REQUEST_DISPLAY_INFO"] as Bundle
        check(names.values["$FORMAT.BUNDLE_KEY_USER_DISPLAY_NAME"] == null) { names }
    }

    val known = "{$KNOWN}"
    val option = checkNotNull(Session().send("get", known).manager.asked).options.single()
    check(option.type == request.type && option.query.values == option.data.values)
    check(option.data.values == mapOf<String, Any?>(
        "$FORMAT.BUNDLE_KEY_REQUEST_JSON" to known,
        "$FORMAT.BUNDLE_KEY_SUBTYPE" to "$FORMAT.BUNDLE_VALUE_SUBTYPE_GET_PUBLIC_KEY_CREDENTIAL_OPTION",
    ))
}

private fun outputs() {
    fun create(more: String, prf: String) =
        Session().send("create", "{$NEW$more}").also { it.manager.onCreate.onResult(created(prf)) }.result()
    fun get(more: String, prf: String) =
        Session().send("get", "{$KNOWN$more}").also { it.manager.onGet.onResult(signed(prf)) }.result()
    val eval = ""","extensions":{"prf":{"eval":$INPUTS,"evalByCredential":null}}"""
    val results = """"results":{"first":"$DERIVED","second":"$OTHER"}"""

    // The server's copy never holds a derived value.
    val made = create(eval, """{"enabled":true,$results}""")
    check(made == Ended("completed", credential("""{"enabled":true}"""), null, Prf(true, DERIVED, OTHER)))
    val signed = get(eval, "{$results}")
    check(signed == Ended("completed", credential("{}"), null, Prf(true, DERIVED, OTHER)))
    check(get("", "{$results}").run { prf == null && credential == credential("{}") })

    check(create(""","extensions":{"prf":{}}""", """{"enabled":false}""").prf == Prf(false, null, null))
    check(create(eval, "null").prf == Prf(false, null, null)) { "a missing answer is not silent" }
    check(get(""","extensions":{"prf":{"evalByCredential":{"AQID":$INPUTS}}}""", "null").prf == Prf(false, null, null))
    check(create("", "null").prf == null && get("", "null").prf == null)

    // A null member is an absent one, and never the text "null" in place of a secret.
    val nulls = get(eval, """{"enabled":null,"results":{"first":"$DERIVED","second":null}}""")
    check(nulls == Ended("completed", credential("{}"), null, Prf(true, DERIVED, null))) { nulls.status }
}

private fun endings() {
    fun create(type: String) = Session().send("create", "{$NEW}")
        .also { it.manager.onCreate.onError(CreateCredentialException(type, "why")) }
    fun get(type: String) = Session().send("get", "{$KNOWN}")
        .also { it.manager.onGet.onError(GetCredentialException(type, "why")) }
    val framework = "android.credentials.CreateCredentialException.TYPE"
    for ((type, status) in listOf(
        "${framework}_USER_CANCELED" to "cancelled", "${framework}_NO_CREATE_OPTIONS" to "unsupported",
        "${DOM}_NOT_ALLOWED_ERROR" to "cancelled", "${DOM}_ABORT_ERROR" to "cancelled",
        "${DOM}_INVALID_STATE_ERROR" to "exists", "${DOM}_NOT_SUPPORTED_ERROR" to "unsupported",
        "${DOM}_CONSTRAINT_ERROR" to "unsupported",
    )) check(create(type).result() == Ended(status, null, null, null)) { type }
    check(create("${DOM}_SECURITY_ERROR").result() == Ended("refused", null, "why", null))

    val reading = "android.credentials.GetCredentialException.TYPE"
    check(get("${reading}_NO_CREDENTIAL").result().status == "missing")
    check(get("${reading}_USER_CANCELED").result().status == "cancelled")
    check(get("${DOM.replace("CREATE", "GET")}_SECURITY_ERROR").result() == Ended("refused", null, "why", null))
    for (type in listOf("${framework}_INTERRUPTED", "${framework}_UNKNOWN", "${DOM}_DATA_ERROR")) {
        check(create(type).reply().exceptionOrNull()?.message == "why") { type }
    }
}

private fun refusals() {
    for ((operation, options) in listOf(
        "create" to "no JSON", "create" to """{"challenge":"AMMP"}""", "get" to """{"challenge":"OcDn"}""",
        "create" to """{$NEW,"extensions":{"prf":{"evalByCredential":{"AQID":$INPUTS}}}}""",
        "create" to "{$NEW}".replace("\"example.org\"", "null"), "create" to "{$NEW}".replace("\"example.org\"", "\"\""),
        "create" to "{$NEW}".replace("\"ada@example.org\"", "null"),
        "get" to """{"challenge":"OcDn","rpId":null}""", "get" to """{"challenge":"OcDn","rpId":""}""", "get" to """{"challenge":"OcDn","rpId":7}""",
    )) {
        val session = Session().send(operation, options)
        check(session.reply().isFailure && session.manager.created == null && session.manager.asked == null) { options }
    }
}

private fun closing() {
    val left = Session().send("get", "{$KNOWN}")
    check(!left.manager.signal.isCanceled)
    left.context.close()
    check(left.manager.signal.isCanceled && left.reply().isFailure)
    left.manager.onGet.onResult(signed("null"))
    check(left.reply().isFailure) { "a closed call replied twice" }
}

private fun support() {
    fun supported(session: Session) = Arguments(session.send("isSupported").reply().getOrThrow()).boolean()
    check(supported(Session()))
    val without = Activity().apply { credentials = null }
    check(!supported(Session(without)))
    check(Session(without).send("create", "{$NEW}").result().status == "unsupported")
    Build.VERSION.SDK_INT = 33
    check(!supported(Session()))
    check(Session().send("get", "{$KNOWN}").result().status == "unsupported")
    Build.VERSION.SDK_INT = 34
}

fun main() {
    val calls = GeneratedLocalCalls()
    check(calls.presentation(ID, "create") == emptySet<String>() && calls.presentation(ID, "get") == emptySet<String>())
    check(calls.presentation(ID, "isSupported") == null) { "a question needs no press" }
    requests()
    outputs()
    endings()
    refusals()
    closing()
    support()
}
