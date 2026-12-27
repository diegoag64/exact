package android.view

/** What the camera and the recorder did to the pictures, in order. */
class Surface { val events = mutableListOf<String>() }

class Display { var rotation = 0 }

class WindowManager { val defaultDisplay = Display() }
