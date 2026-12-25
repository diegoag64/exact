package exact.modules.exact_passkeys

import android.app.Activity
import android.credentials.CreateCredentialException
import android.credentials.CreateCredentialRequest
import android.credentials.CreateCredentialResponse
import android.credentials.CredentialManager
import android.credentials.CredentialOption
import android.credentials.GetCredentialException
import android.credentials.GetCredentialRequest
import android.credentials.GetCredentialResponse
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.os.OutcomeReceiver
import exact.android.ExactModuleContext
import kotlin.coroutines.Continuation
import kotlin.coroutines.suspendCoroutine
import org.json.JSONObject

// Password managers read the bundles that the androidx.credentials library writes.
private const val FORMAT = "androidx.credentials"
private const val PASSKEY = "$FORMAT.TYPE_PUBLIC_KEY_CREDENTIAL"
private const val KEY = "$FORMAT.BUNDLE_KEY"

private fun manager(context: ExactModuleContext): CredentialManager? {
    if (Build.VERSION.SDK_INT < 34) return null
    return checkNotNull(context.androidContext).getSystemService(CredentialManager::class.java)
}

internal suspend fun isSupported(context: ExactModuleContext): Boolean = manager(context) != null

// `getString` reads a null member as the text "null".
private fun JSONObject.text(name: String) = (opt(name) as? String)?.ifEmpty { null }
private fun JSONObject.required(name: String) = requireNotNull(text(name)) { "$name is missing" }

internal suspend fun create(context: ExactModuleContext, options: String): PasskeyResult {
    val json = JSONObject(options)
    json.getJSONObject("rp").required("id")
    val user = json.getJSONObject("user")
    val shown = Bundle().apply {
        putCharSequence("${KEY}_USER_ID", user.required("name"))
        putCharSequence("${KEY}_USER_DISPLAY_NAME", user.text("displayName"))
    }
    val prf = json.optJSONObject("extensions")?.optJSONObject("prf")
    require(prf == null || prf.isNull("evalByCredential")) { "evalByCredential works in get" }
    val manager = manager(context) ?: return ended("unsupported")
    val query = bundle("CREATE_PUBLIC_KEY_CREDENTIAL_REQUEST", options)
    val data = Bundle(query).apply { putBundle("${KEY}_REQUEST_DISPLAY_INFO", shown) }
    val request = CreateCredentialRequest.Builder(PASSKEY, data, query)
        .setAlwaysSendAppInfoToProvider(true)
        .build()
    return ceremony<CreateCredentialResponse, CreateCredentialException>(
        context, prf != null, { it.data.getString("${KEY}_REGISTRATION_RESPONSE_JSON") },
    ) { activity, signal, reply -> manager.createCredential(activity, request, signal, activity.mainExecutor, reply) }
}

internal suspend fun get(context: ExactModuleContext, options: String): PasskeyResult {
    val json = JSONObject(options)
    json.required("rpId")
    val prf = json.optJSONObject("extensions")?.optJSONObject("prf")
    val asked = prf != null && (!prf.isNull("eval") || (prf.optJSONObject("evalByCredential")?.length() ?: 0) > 0)
    val manager = manager(context) ?: return ended("unsupported")
    val data = bundle("GET_PUBLIC_KEY_CREDENTIAL_OPTION", options)
    val request = GetCredentialRequest.Builder(Bundle())
        .addCredentialOption(CredentialOption.Builder(PASSKEY, data, data).build())
        .build()
    return ceremony<GetCredentialResponse, GetCredentialException>(
        context, asked, { it.credential.data.getString("${KEY}_AUTHENTICATION_RESPONSE_JSON") },
    ) { activity, signal, reply -> manager.getCredential(activity, request, signal, activity.mainExecutor, reply) }
}

private fun bundle(subtype: String, options: String) = Bundle().apply {
    putString("${KEY}_SUBTYPE", "$FORMAT.BUNDLE_VALUE_SUBTYPE_$subtype")
    putString("${KEY}_REQUEST_JSON", options)
}

/** Everything here runs on the main thread, so a call gets one reply. */
private suspend fun <Answer, Refusal : Exception> ceremony(
    context: ExactModuleContext,
    asked: Boolean,
    json: (Answer) -> String?,
    open: (Activity, CancellationSignal, OutcomeReceiver<Answer, Refusal>) -> Unit,
): PasskeyResult = suspendCoroutine { continuation ->
    var waiting: Continuation<PasskeyResult>? = continuation
    fun finish(result: Result<PasskeyResult>) {
        val reply = waiting ?: return
        waiting = null
        reply.resumeWith(result)
    }
    val signal = CancellationSignal()
    context.onStop {
        signal.cancel()
        finish(Result.failure(IllegalStateException("Cancelled")))
    }
    val receiver = object : OutcomeReceiver<Answer, Refusal> {
        override fun onResult(result: Answer) =
            finish(runCatching { completed(checkNotNull(json(result)), asked) })
        override fun onError(error: Refusal) = finish(runCatching { ended(error) })
    }
    // A call retired before this ran has its reply already.
    if (waiting != null) {
        runCatching { open(checkNotNull(context.androidContext) as Activity, signal, receiver) }
            .onFailure { finish(Result.failure(it)) }
    }
}

private fun completed(text: String, asked: Boolean): PasskeyResult {
    val credential = JSONObject(text)
    val extensions = credential.optJSONObject("clientExtensionResults")
    val prf = extensions?.optJSONObject("prf")
    // The app posts the credential to its server, which must not learn the outputs (WebAuthn 10.1.4).
    val enabled = prf?.opt("enabled") as? Boolean
    if (prf != null) {
        extensions.put("prf", JSONObject().apply { if (enabled != null) put("enabled", enabled) })
    }
    val outputs = prf?.optJSONObject("results")
    return PasskeyResult(
        status = "completed",
        credential = credential.toString(),
        prf = if (!asked) null else PasskeyPrf(
            enabled = enabled ?: (outputs != null),
            first = outputs?.text("first"),
            second = outputs?.text("second"),
        ),
        message = null,
    )
}

private fun ended(status: String, message: String? = null) =
    PasskeyResult(status = status, credential = null, prf = null, message = message)

private fun ended(error: Exception): PasskeyResult {
    val type = when (error) {
        is CreateCredentialException -> error.type
        is GetCredentialException -> error.type
        else -> throw error
    }
    // The platform's types and the WebAuthn errors of a password manager end alike.
    val status = when (type.substringAfterLast("TYPE_")) {
        "USER_CANCELED", "NOT_ALLOWED_ERROR", "ABORT_ERROR" -> "cancelled"
        "NO_CREDENTIAL" -> "missing"
        "INVALID_STATE_ERROR" -> "exists"
        "NO_CREATE_OPTIONS", "NOT_SUPPORTED_ERROR", "CONSTRAINT_ERROR" -> "unsupported"
        "SECURITY_ERROR" -> "refused"
        else -> throw error
    }
    return ended(status, error.message.takeIf { status == "refused" })
}
