package exact.android

typealias LaunchQueueActivity = CaptureActivity
internal inline fun ExactActivity.inLaunchOrder(launch: () -> Unit) = launch()
