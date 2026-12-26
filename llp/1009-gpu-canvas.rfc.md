# LLP 1009: The GPU canvas

**Type:** RFC
**Status:** Partly built: the trait, its test stage and the iOS and macOS hosts
**Systems:** a canvas's drawer (`gpu/surface`); its adapter to the frame thread (`game/surface`); the build's shader bake (`gpu/bake`); the Apple world table (`apple/world`)
**Related:** LLP 1172 (P9, P11, P12); LLP 1183 D0 to D2; LLP 1187.000 A14; LLP 1221.000 D6
**Governs:** `gpu/surface/`, `game/surface/`, `gpu/bake/src/surface.rs`, `apple/world/src/surface.rs`, `apple/tool/src/build/surface.rs`, `apps/surface-meter/`

## Properties

| Id | Statement | Check | Status |
|---|---|---|---|
| `1009/rest-draws-nothing` | A surface that returned `Next::Rest` draws nothing until an input, a resize or a wake (D3). | `cargo test --manifest-path gpu/Cargo.toml -p exact-gpu-surface --test stage` | holds |
| `1009/one-wake-one-draw` | Wakes before a draw ask for one draw together, and a wake during a draw asks for one more (D4). | `cargo test --manifest-path gpu/Cargo.toml -p exact-gpu-surface --test stage` | holds |
| `1009/loss-redraws` | After a device loss `device` runs again and the picture is the same (D3). | `cargo test --manifest-path game/Cargo.toml -p exact-apple-world --test metal_surface` | holds |

## Summary

An app that is not a game declares a `canvas` in Contract and draws it in Rust with its own
shaders. The case that sets the bar is a terminal: 200 by 60 cells, up to 120 Hz while output
streams, and no work at rest. An app without such a canvas ships the same bytes (P9).

The [authors' page](../contract/reference/docs/recipes/gpu-module.md) shows a whole app.

## 1. The trait

**D1. The app implements `Surface`, from a crate that depends on `gpu/device` alone.** `app.json`
names the type for each canvas surface: `"surfaces": { "meter": "meter_view::Meter" }`.

**D2. A host mounts it as a `World`.** The adapter `game/surface` implements the interface that a
game's world has, so `game/mount` paces, sleeps, recovers and presents for both. A second mount
would repeat the hardest code (P11). `surfaces` and `worlds` share one generated table, and an
app can have both. The adapter links no game session.

**D3. Each method has one time to run.**

| Item | When it runs |
|---|---|
| `ARGS`, `PIPELINES` | The build reads them. |
| `new(cx)` | Once for each mount. State on the CPU only. |
| `device(gpu)` | After `new`, and again after each device loss. Makes buffers and textures. |
| `args(args, cx)` | Before the first draw, and when a value changed. The latest values win. |
| `input(input, cx)` | For each pointer event, key, focus change and message. |
| `draw(view, gpu)` | Once after any of the above, after a resize or a wake, and when `Next` asks. A draw with no pass leaves the picture as it is. |

- `Next` is `Rest`, `At(time)` or `Frame`, at up to 120 Hz.
- `View` has the size in pixels, the scale, the frame's clock and whether the surface has focus.
- `Gpu` holds the declared pipelines and writes a `gpu/device` `Frame`. k bytes written are k bytes
  uploaded.
- When the display skips a picture, the adapter presents it again. The author does not see it.

No host passes arguments yet, so the build refuses a `canvas` that passes one.

## 2. Ownership and wake-up

**D4. The app's own thread wakes the surface.** `cx.waker()` is `Send` and `Clone`. `wake()` asks for
one frame, however often it is called before that frame, and does nothing after the unmount. The
mount holds one coalesced flag for it, which survives a wake during a draw.

**D5. The mounted surface owns its state, on its own frame thread.** Nothing is process-wide (P12).
The state lives as long as the `canvas` node. While hidden it stays and draws nothing. A surface has
no save file, since two surfaces of one name would need one lock (LLP 1187.000 A14).

**D6. Bulk data stays out of Contract.** A terminal's crate opens its connection, parses the bytes and
keeps the scrollback. Contract passes settings in and hears events.

- **In:** `postMessage(text, name)`, within the mount's queue of 64 entries and 64 KiB.
- **Out:** `cx.publish(json)` keeps only the newest object, which `exactSurface(name)` reads.
- **Failure:** an error at run time ends the surface, not the app.

**D7. An edit to Rust or WGSL rebuilds the app and restarts it.** An edit to Contract keeps the surface
mounted while its `canvas` node survives.

## 3. Shaders

**D8. There is one WGSL source, and the build compiles it.** The build compiles the surface's crate for
the build machine, reads `PIPELINES`, bakes the platform's shaders with `gpu/bake` and puts them in the
generated table. The author runs nothing. The crate must therefore build on the build machine, which
`cargo test` needs too.

**D9. A native release build holds no WGSL.** There `wgsl!` expands to the file's name alone, and the
baked bundle gives each pipeline's shader key by the pipeline's place in `PIPELINES`. The list must
therefore be the same for every target. A bundle baked for a list of another length is refused, and so
is a shader that `draw` makes from WGSL.

**D10. Render pipelines only.** Compute waits for a user.

## 4. Hosts

| Host | State |
|---|---|
| iOS, macOS | Built. A view in the canvas's node, one pointer, keys, focus, `postMessage` and `exactSurface` |
| Android, web, Linux, Windows | `exact check` refuses `surfaces` by name |

Each mounted surface has its own device and thread; sharing a device is deferred (LLP 1221.000 D6). One
at a time is supported, since two have not been measured.
