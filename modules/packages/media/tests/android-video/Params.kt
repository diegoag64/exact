package android.hardware.camera2.params

import android.hardware.camera2.CameraCaptureSession
import android.hardware.camera2.CaptureRequest
import android.util.Size
import android.view.Surface
import java.util.concurrent.Executor

class StreamConfigurationMap(private val sizes: Array<Size>?) {
    fun getOutputSizes(type: Class<*>) = sizes
}

class OutputConfiguration(surface: Surface)

class SessionConfiguration(
    type: Int, outputs: List<OutputConfiguration>, val executor: Executor, val callback: CameraCaptureSession.StateCallback,
) {
    companion object { const val SESSION_REGULAR = 0 }

    var sessionParameters: CaptureRequest? = null
}
