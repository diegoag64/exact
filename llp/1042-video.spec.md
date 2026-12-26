# LLP 1042: Video: browser semantics, native playback

**Type:** Spec
**Status:** Stub; public text pending

`video` is a replaced leaf element with the browser's semantics. On the web it is an `HTMLVideoElement`; on Apple hosts AVFoundation's player and its views do the decoding, controls and presentation.

`video` and `audio` can hold HTML's `source` elements instead of a `src`. A browser plays the first file that it can, by `type`. A transparent video needs this, because no file format is transparent in every browser. An app plays one address, so the compiler gives it the first file whose `type` its platform can play. Linux and Windows take one `src`.

Android's `MediaPlayer` drops the alpha of VP9 and plays no HEVC with alpha. A `source` with `alpha="stacked"` names an ordinary file for it: the upper half of each frame is the picture, with colours that are not multiplied by their opacity, and the lower half is the mask. One decoded frame holds both, so seeking and speed cannot separate them, and the player keeps its sound and its events. The canvas draws the frame twice at the video's place in the paint order, the second time as a mask, so it needs no OpenGL and works from Android 10. An ordinary video stays a view behind the canvas, whose shape the canvas clears.

Its public text has not been written. Cite it by number, and do not rely on content it does not yet have.
