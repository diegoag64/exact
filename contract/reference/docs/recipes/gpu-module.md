# Recipe: a canvas that you draw with the GPU

An app can draw a `canvas` in Rust with its own WGSL shaders: a meter, a waveform, a
terminal. You write a type that implements `Surface` and name it in `app.json`. The build
compiles the shaders and links the type into the app.

iOS and macOS have this today. `exact check` refuses `surfaces` for Android, the web,
Linux and Windows. The trait may still change until the text-grid library and an example
terminal are built on it.

For a game with a simulation, use `worlds` and the [game guide](../../../../game/GUIDE.md).

## The files

[`apps/surface-meter`](../../../../apps/surface-meter) is a whole app: a bar whose width
follows a number that the app sends. `app.json` names the crate and the type for each
canvas surface:

```json
{ "app": { "id": "org.example.meter", "name": "Meter" }, "surfaces": { "meter": "meter_view::Meter" } }
```

The Contract places the canvas, sends it text and reads what it publishes:

```text
type Meter = {
  tapped: number,
}

component MeterApp:
  state level = 0
  resource meter = exactSurface("meter") as shape Meter

  action set(next: number):
    level = next
    postMessage(`${next}`, "meter")

  view:
    column gap=12:
      canvas surface=meter() width=320 height=48
      button press=set(0.75) min-height=44:
        text "High"
      text `Tapped at ${meter.tapped}`
```

`Cargo.toml` beside `app.json` is the crate itself, as here, or lists the crate as a path
dependency. `exact-gpu-surface` is a path into your Exact checkout.

```toml
[package]
name = "meter-view"
version = "0.1.0"
edition = "2024"

[dependencies]
exact-gpu-surface = { path = "../exact/gpu/surface" }
```

`src/lib.rs` draws, and `src/bar.wgsl` holds the `corner` and `fill` shaders:

```rust
use exact_gpu_surface::*;

pub struct Meter {
    level: f32,
    bar: Option<VertexBuffer>,
}

impl Surface for Meter {
    const PIPELINES: &'static [Pipeline] = &[Pipeline {
        wgsl: wgsl!("bar.wgsl"),
        vertex: "corner",
        fragment: "fill",
        instance: &[VertexFormat::Float32x4, VertexFormat::Unorm8x4],
        bindings: &[],
        topology: Topology::TriangleStrip,
        blend: Blend::Over,
    }];

    fn new(_cx: &mut Cx) -> Result<Self, Refusal> {
        Ok(Self { level: 0.0, bar: None })
    }

    fn device(&mut self, gpu: &mut Gpu<'_>) -> Result<(), Refusal> {
        self.bar = Some(gpu.vertex_buffer(20)?);
        Ok(())
    }

    fn input(&mut self, input: Input<'_>, cx: &mut Cx) {
        match input {
            Input::Message(level) => {
                if let Some(level) = level.parse::<f32>().ok().filter(|l| l.is_finite()) {
                    self.level = level.clamp(0.0, 1.0);
                }
            }
            Input::Pointer(p) if p.phase == Phase::Down => {
                let _ = cx.publish(format!("{{\"tapped\":{}}}", self.level));
            }
            _ => {}
        }
    }

    fn draw(&mut self, _view: &View, gpu: &mut Gpu<'_>) -> Result<Next, Refusal> {
        let bar = self.bar.ok_or("device runs before draw")?;
        // The corners in clip space, then the colour.
        let mut one = Vec::with_capacity(20);
        for edge in [-1.0, -1.0, self.level * 2.0 - 1.0, 1.0] {
            one.extend(edge.to_le_bytes());
        }
        one.extend([40, 180, 90, 255]);
        gpu.write(bar, 0, &one)?;
        gpu.pass([0.8, 0.8, 0.8, 1.0], |pass| {
            pass.pipeline(0);
            pass.vertices(bar);
            pass.draw(4, 1);
        })?;
        Ok(Next::Rest)
    }
}
```

Run `exact check macos`, then `exact build macos`. For iOS, build from your Exact checkout,
because `exact dev ios` and `exact build ios` use a host that cannot link your crate:

```sh
cargo run --locked -p exact-apple-tool --bin exact-apple-tool -- build simulator core development --app ../meter/app.contract
```

## When each method runs

| Item | When |
|---|---|
| `PIPELINES` | The build reads it and compiles each shader. Declare the same list for every target. |
| `new(cx)` | Once each time the canvas is mounted. There is no GPU yet. |
| `device(gpu)` | Before the first `draw`, and again after the system takes the GPU away. Make every buffer and texture here. |
| `input(input, cx)` | For each pointer event, key, focus change and message. |
| `draw(view, gpu)` | Once after an input, a resize or a wake, and when the last `draw` asked for it. |

`draw` returns `Next::Rest` to wait for the next event, `Next::At(time)` to draw at a time on
`view.time`'s clock, or `Next::Frame` to draw at the display's next update, up to 120 Hz.
Return `Rest` when nothing moves: a surface at rest does no work. If `draw` calls no `gpu.pass`,
the picture stays as it is.

Give `gpu.pass` an opaque colour. The canvas does not show what is behind it, so transparent
parts of a picture can come out black.

All methods run on the surface's own thread. The state lives as long as the `canvas` node,
including while it is hidden, and nothing saves it.

An `Err` ends the surface and leaves the rest of the app running. The reason goes to the
system log on iOS and to standard error on macOS.

## Draw when your own data arrives

A crate that reads a socket keeps the bytes to itself and wakes the surface. Give the thread
that reads a waker from `new`:

```rust
let waker = cx.waker();
std::thread::spawn(move || {
    // Store the new data where `draw` reads it, then ask for a frame.
    waker.wake();
});
```

Many wakes before a frame give one `draw`. A wake during a `draw` gives one more, and a wake
after the canvas is gone does nothing.

## Talk to the app

- **In:** `postMessage(text, "meter")` arrives as `Input::Message`. Send it once the canvas is
  on the screen; a message sent earlier is dropped.
- **Out:** `cx.publish(json)` gives one JSON object of up to 64 KiB, which
  `exactSurface("meter")` reads. The app sees the newest object, so publish the current state
  and not a list of events.
- **Arguments:** `surface=meter(level=level)` is refused for now. Send the value with
  `postMessage`.
- **Input:** a surface hears one pointer, physical keys and focus.

Mount one of these canvases at a time. Two at once have not been measured.

## Test without a GPU

`Stage` runs the surface in `cargo test` with a clock that the test moves. It checks each
frame as a device would and keeps its commands:

```rust
#[test]
fn a_message_moves_the_bar_once() {
    let mut stage = Stage::<Meter>::new().unwrap();
    stage.run(Duration::from_secs(1)).unwrap();
    stage.input(Input::Message("0.75"));
    stage.run(Duration::from_secs(60)).unwrap();
    assert_eq!(stage.frames().len(), 2);
}
```

Call `stage.lose()` to check that `device` makes everything again.

## When the build refuses

| Message | What to do |
|---|---|
| `surface "terminal" has no drawer. …` | Add the canvas's name to `surfaces`. |
| `"terminal" is in "surfaces" and in "worlds". Keep one.` | Remove one of the two keys. |
| `surface "terminal" cannot take arguments yet. …` | Send the value with `postMessage`. |
| `terminal_view must also build on this machine, which bakes its shaders. …` | Move device-only dependencies under `[target.…dependencies]`. |
| `terminal_view PIPELINES[0], cells.wgsl:14: …` | Fix the shader at that line. |
| `Declare this shader in PIPELINES. …` | Move a shader made with raw commands into `PIPELINES`. An app holds no WGSL. |
