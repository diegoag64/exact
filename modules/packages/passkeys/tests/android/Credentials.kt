package android.credentials

import android.app.Activity
import android.os.Bundle
import android.os.CancellationSignal
import android.os.OutcomeReceiver
import java.util.concurrent.Executor

class CreateCredentialException(val type: String, message: String?) : Exception(message)
class GetCredentialException(val type: String, message: String?) : Exception(message)
class CreateCredentialResponse(val data: Bundle)
class Credential(val data: Bundle)
class GetCredentialResponse(val credential: Credential)

class CreateCredentialRequest(val type: String, val data: Bundle, val query: Bundle, val named: Boolean) {
    class Builder(private val type: String, private val data: Bundle, private val query: Bundle) {
        private var named = false
        fun setAlwaysSendAppInfoToProvider(value: Boolean) = apply { named = value }
        fun build() = CreateCredentialRequest(type, data, query, named)
    }
}

class CredentialOption(val type: String, val data: Bundle, val query: Bundle) {
    class Builder(private val type: String, private val data: Bundle, private val query: Bundle) {
        fun build() = CredentialOption(type, data, query)
    }
}

class GetCredentialRequest(val options: List<CredentialOption>) {
    class Builder(data: Bundle) {
        private val options = mutableListOf<CredentialOption>()
        fun addCredentialOption(option: CredentialOption) = apply { options.add(option) }
        fun build() = GetCredentialRequest(options)
    }
}

/** Holds one request until the test answers for the person. */
class CredentialManager {
    var created: CreateCredentialRequest? = null
    var asked: GetCredentialRequest? = null
    lateinit var signal: CancellationSignal
    lateinit var onCreate: OutcomeReceiver<CreateCredentialResponse, CreateCredentialException>
    lateinit var onGet: OutcomeReceiver<GetCredentialResponse, GetCredentialException>

    fun createCredential(
        activity: Activity, request: CreateCredentialRequest, signal: CancellationSignal, executor: Executor,
        reply: OutcomeReceiver<CreateCredentialResponse, CreateCredentialException>,
    ) { created = request; this.signal = signal; onCreate = reply }

    fun getCredential(
        activity: Activity, request: GetCredentialRequest, signal: CancellationSignal, executor: Executor,
        reply: OutcomeReceiver<GetCredentialResponse, GetCredentialException>,
    ) { asked = request; this.signal = signal; onGet = reply }
}
