# A game on Meta Quest (OpenXR on Android)

A game can be built as a native Meta Quest 3 / 3S / Pro app: the Android APK
starts immersive in the headset and the world draws in stereo from the
headset's pose, through OpenXR and Vulkan. The controllers reach the world as
input ("Controllers" below). The HUD and menus (Contract) are not drawn in
the headset: they keep running, unseen, so a game draws what it needs there
in its world.

## Opting in

- `app.json`: `"host": { "android": { "xr": "quest" } }`. With it the game's
  `bun exact.mjs android` builds a Quest APK. Leave it out for a phone APK.
  The key is a build switch, not a variant (a game takes no variants): the
  Quest APK requires head tracking, so phones refuse to install it.
- Place the world with `Game::xr_stage` (as for WebXR, `game/engine/src/xr.rs`):
  `XrStage::tabletop` stands a board on a table in front of the player. The
  reference space is OpenXR's `LOCAL_FLOOR` (the floor where the app started),
  or `LOCAL` with the floor put 1.6 m under the head where a runtime has no
  `LOCAL_FLOOR`.
- `Game::xr_args(&mut args)` adjusts the canvas's arguments while the app
  runs in a headset (each bind, before the world sees it). Hexguard turns its
  menu's attract diorama into the level, played with the hands, since the
  menus are not drawn there. Without it the arguments are the app's.
- `Game::xr_passthrough(world, args)` stands the world in the player's real
  room instead of under the game's sky ("Passthrough" below).

## What the build does

- `scripts/agent-android.mjs` builds the OpenXR artifact (`gpu/openxr`,
  `libexact_openxr.so`; `stageOpenxrArtifact`) in exact2's own workspace and
  packages it beside the GPU module, with the Khronos OpenXR loader
  (`libopenxr_loader.so`, Maven Central's
  `org.khronos.openxr:openxr_loader_for_android`, version and sha256 pinned in
  `OPENXR_LOADER`, cached under `~/.cache/exact/openxr-loader`;
  `stageOpenxrLoader`). No other APK has either. The GPU module is the same as
  a phone's: it has no OpenXR in it.
- `host/android/app/build.gradle.kts` adds to the manifest: the launcher
  activity's `com.oculus.intent.category.VR` and
  `org.khronos.openxr.intent.category.IMMERSIVE_HMD` categories,
  `com.oculus.supportedDevices` (`quest3|quest3s|questpro`), the required
  `android.hardware.vr.headtracking` feature, the optional
  `com.oculus.feature.PASSTHROUGH` feature, the loader's
  `org.khronos.openxr.permission.OPENXR` / `OPENXR_SYSTEM` permissions and its
  runtime-broker `<queries>`, and a landscape activity.

## What runs

The OpenXR artifact (`gpu/openxr`), which the Android host loads where the
APK has it (`host/painted/src/surfaces/headset.rs`). It never links the GPU
module or wgpu: it reaches the module through the module's C exports
(`gpu/src/vulkan.rs`), and the module through them makes its device and
draws its canvas as on any other host.

1. The host calls the artifact's `xr_android_init` as it calls a GPU
   artifact's `gpu_android_init`: it keeps the Java VM and the application
   `Context`. `ExactActivity` registers itself as
   `dev.exact.canvas.Immersive.activity` before the host boots; the artifact
   reads it over JNI and gives it to the loader and `xrCreateInstance`
   (`XR_KHR_android_create_instance`).
2. Making the device. Once the primary GPU module is open, and before it
   makes its device, the host calls `xr_open` with the module's path: the
   artifact makes the OpenXR instance and system, hands the module the
   `xr-debug` switches (`gpu_debug_switches`) and a Vulkan provider
   (`gpu_vulkan_provider`). The module then makes its device as it always
   does (`gpu_prepare`, at boot), but through the provider's hooks, which
   are `XR_KHR_vulkan_enable2`'s: the runtime makes the `VkInstance` (with
   the extensions wgpu-hal wants), chooses the physical device and makes the
   `VkDevice` (wgpu-hal's extensions and features for the granted wgpu
   features, Vulkan 1.1, queue family 0 / index 0 as wgpu-hal opens). Where
   the GPU has them, the device also gets `MULTIVIEW` with
   `max_multiview_view_count = 2` (the provider's `multiview_views`; wgpu's
   default limit is 0, which refuses a two-view pass) and
   `MULTISAMPLE_ARRAY`, for single-pass stereo at 4x; the log line `device …
   multiview … multisample array …` says what was granted. wgpu wraps both
   (`Instance::from_raw`, `expose_adapter`, `device_from_raw`,
   `create_adapter_from_hal`, `create_device_from_hal`), and the provider's
   last hook makes the session on that device. The wgpu instance is made
   with the module's instance flags and no backend of its own, then given
   the runtime's adapter: not with `wgpu::Instance::from_hal`, whose
   instance takes wgpu-core's default flags (see "What the headset drew
   white" below). With no loader or runtime (a phone) `xr_open` says so in
   the log and the module makes its device as always: the app draws to its
   window.
3. Each frame the host renders, it asks the artifact first (`xr_render`): the
   first canvas it asks for draws into the headset instead of its window
   (`gpu_render` is not called for it), and any other draws nowhere. Events are polled
   (`READY` begins the session, asks for 72 Hz through
   `XR_FB_display_refresh_rate` and for the sustained-high CPU level
   through `XR_EXT_performance_settings`; `STOPPING` ends it; losing focus tells the
   canvas `Interrupted`, regaining it `Resumed`), then `xrWaitFrame` (the
   host's thread is paced by the headset), `xrBeginFrame`, `xrLocateViews`,
   the swapchain image is acquired and waited for, the canvas draws a stereo
   frame into it (`gpu_render_stereo`, which wraps the `VkImage` and calls
   `Module::render_xr_stereo`, below), the module hands the image back in
   `COLOR_ATTACHMENT_OPTIMAL`, and `xrEndFrame` submits one projection layer
   (over the real room where the canvas drew the frame for it: "Passthrough").
   The world advances to the frame's predicted display time at its own tick
   rate (`Game::HZ`), and the frame draws between its last two ticks.
4. The swapchain: one colour swapchain at 1.2 times the runtime's recommended
   size on a Quest (`QUEST_EYE_SCALE`, "Eye size and detail"; a PC's runtime
   keeps its own) with two array layers (left, right), sRGB (the canvas's own format when the
   runtime offers it, `gpu_vulkan_format`, else `R8G8B8A8_SRGB`, else
   `B8G8R8A8_SRGB`), each image wrapped by the module as a wgpu `D2` texture
   of two layers the first time it is drawn into. No depth swapchain yet.
5. Foveation: `XR_FB_foveation` (HIGH, dynamic) is applied to the colour
   swapchain where offered, and a stereo frame's multiview pass draws under
   the fragment density map the runtime lends with each image ("Foveation"
   below, with what it measured).
6. Each eye's matrices: the view is the inverse of the eye's pose
   (`pose_view`, `gpu/openxr/src/pose.rs`), the projection the asymmetric
   frustum of its field of view with 0–1 depth, near 0.05 m and far 200 m
   (`fov_projection`; not reversed). `XrStage::eye` then places the world.

### The stereo entry

```rust
// gpu/src/xr.rs
pub struct XrStereo {
    pub target: wgpu::Texture,          // D2, 2 array layers (left, right)
    pub size: (u32, u32),               // each layer's pixels
    pub views: [[f32; 16]; 2],          // reference space → eye, column-major
    pub projections: [[f32; 16]; 2],    // eye → clip, 0–1 depth
    pub passthrough: bool,              // the host can show the real room behind the frame
}
// gpu/src/lib.rs, trait Surface
fn render_xr_stereo(&mut self, frame: &Frame, device: &wgpu::Device, queue: &wgpu::Queue,
                    stereo: &XrStereo, format: wgpu::TextureFormat) -> Option<bool>;
```

The default draws each layer through `Surface::render_xr` (the WebXR per-eye
path: one encode and submit per eye) using `XrStereo::eye_views`. The game
renderer (`game/render/src/surface/xr.rs`, `encode_stereo`) overrides it and
draws `XrStereo::array_view` in one multiview pass (`game/render/src/stereo.rs`):
the frame's shared work (skinning, cull, the sun's shadow, light lists, levels
of detail, translucent order) once on a camera whose frustum holds both eyes',
the forward and translucent passes with `@builtin(view_index)`. Without
`MULTIVIEW` (or `MULTISAMPLE_ARRAY` at 4x) it falls back to per eye.
`Surface::xr_stereo_mode` says which ran (`multiview-direct-4x`, …).

Every immersive frame takes the immersive quality profile
(`game/render/src/profile.rs`): direct frames (shaded and tonemapped straight
into the eye's sRGB layer, no HDR image or tone pass), 4x MSAA resolved at
the end of the pass, one 1024² sun shadow layer fit to `XrStage::extent` and
cached for what stands still, no bloom, ambient occlusion, caustics or water
shafts, at most 8 local lights, and models' coarse levels at 3× the eye's
distance. Stereo frames also skip render hooks and soft particles.

The MSAA attachments: on the per-eye path they are single-layer and
`TRANSIENT_ATTACHMENT` (lazily allocated memory on Adreno, never in DRAM). A
multiview frame's are two-layer, and wgpu 30 refuses transient textures of
more than one layer (`InvalidTransientTextureLayerCount`), so they take real
memory: at 1680×1760 a layer, 4x colour (RGBA8) and depth (Depth32Float)
are 2 × 90 MiB = 180 MiB. Their contents are still discarded at the end of
the pass, so on a tiler they cost memory, not bandwidth.

## Foveation

Fixed foveated rendering draws the edges of each eye's image, which the
lenses show at fewer pixels a degree than its middle, with fewer fragments.
On Vulkan a Quest's runtime does it through a fragment density map
([`VK_EXT_fragment_density_map`](https://docs.vulkan.org/refpages/latest/refpages/source/VK_EXT_fragment_density_map.html)):
a small image, a layer an eye, whose texels say how dense the fragments are
in the part of the eye's image they cover. A render pass that has it as its
density attachment draws each tile at that density. The images drawn into
are ordinary ones here (`fragmentDensityMapNonSubsampledImages`), so the
driver fills each whole again as the pass ends: a coarse tile's fragments
are repeated over blocks of two by two pixels or more. Copies of the image
(the eye capture) and the compositor read it as before.

**Measured on a Quest 3, it pays only where the frame is bound by its
pixels.** In Hexguard's level the map itself costs about what the coarser
edges save ("What it costs" below). In its town with the head leant in, at
1.4 times the recommended eye size, it saved 3.6 ms of 19 ("Eye size and
detail"). It is on where the runtime lends the maps, HIGH and dynamic (the
runtime lowers the level while the GPU has time to spare); `no-foveation`
turns it off.

How it reaches a frame:

1. `xr_open` enables `XR_FB_foveation_vulkan` where the runtime has it with
   `XR_FB_foveation`, its configuration and `XR_FB_swapchain_update_state`,
   and the provider says so (`VulkanProvider::density_maps`).
2. The GPU module (`gpu/src/vulkan/density.rs`) reads what the GPU has and
   makes the device with `VK_EXT_fragment_density_map`, `fragmentDensityMap`
   and `fragmentDensityMapNonSubsampledImages` only where the provider asked,
   the GPU has both features and takes `R8G8_UNORM` as a density map. The
   `device …` line lists every feature and property read, and whether the
   device was made with them (`density map enabled`). `gpu_density_maps`
   tells the OpenXR host.
3. The session then makes its colour swapchain with
   `XrSwapchainCreateInfoFoveationFB` (`FRAGMENT_DENSITY_MAP_BIT_FB`) chained,
   and enumerates its images with `XrSwapchainImageFoveationVulkanFB` chained
   to each: the map's `VkImage` and size. A runtime that refuses gets the
   plain swapchain. The profile is applied as before (`foveate`,
   `xrUpdateSwapchainFB`), and the runtime writes it into the maps.
4. Each frame's `StereoTarget` carries the acquired image's map
   (`density_map`, `density_width`, `density_height`). The module gives it to
   the image the first time it wraps it (`density::attach`).
5. wgpu has no density maps, so the patched wgpu-hal attaches them
   (`vendor/wgpu-hal/EXACT-PATCHES.md`, 20). The first map latches the
   device: from then on every render pass and pipeline of two views has a
   density attachment, a pass that resolves or draws into a swapchain image
   takes that image's map, and any other takes the device's own map of full
   density. A pipeline must be made for a pass compatible with the one it
   draws in, and the attachment is part of that; with the map on every
   multiview pass and pipeline, all of them fit. The stereo pipelines are
   made in the first stereo frame, after the latch. A device that made a
   multiview pass before its first map is not latched, and says so.
6. The renderer says which stereo frames take the maps
   (`exact_gpu::foveate`): one drawn straight into the eyes' image. A stereo
   frame through an HDR image draws under the full-density map, since only
   its tone pass would be foveated.

What keeps the path it had: a frame drawn an eye at a time (its passes have
one view and no map), a PC's runtime (the provider never asks), a phone (no
provider), a runtime without the extension or that refuses the swapchain, a
GPU without the features, and `no-foveation`. In all of these the device is
made without the extension and no pass changes.

`perf mode=` and `stereo frames draw` end in `+fdm` when the last stereo
frame drew under the runtime's map, and in `+fdm-flat` when under the
full-density one.

### What a Quest 3 reports

Adreno 740, driver build `810c66ceb7` of 24 June 2026, Vulkan 1.1 (December 2026):

| | |
|---|---|
| `fragmentDensityMap`, `…NonSubsampledImages` | true, true |
| `fragmentDensityMapDynamic` | false |
| density texel size | 16×16 to 256×256 pixels |
| `fragmentDensityInvocations` | false |
| formats that can be a density map | `R8G8_UNORM` alone, of Vulkan 1.0's formats |
| `VK_EXT_fragment_density_map2` | `fragmentDensityMapDeferred` true, `subsampledLoads` false, `subsampledCoarseReconstructionEarlyAccess` false, 6 subsampled array layers, 16,777,216 subsampled samplers |
| `VK_QCOM_fragment_density_map_offset` | feature true, granularity 8×8 |
| the runtime's maps | one a swapchain image (3), 53×55 texels for 1680×1760 eyes: 32 pixels a texel |

OpenXR does not name the map's format, layers or layout. The format can only
be `R8G8_UNORM`. The layers are two: with a view of two layers each eye
draws under its own pattern, the other's mirrored (below). The layout cannot
be read back; the pass declares `FRAGMENT_DENSITY_MAP_OPTIMAL_EXT` and draws
correctly. The runtime's image takes 21,684 bytes, where an image this
device makes of that size and format takes 7,040 with one layer and 16,384
with two, so it is not made as an app's would be.

### What it does to the picture

Eye captures of level 1, paused, from a fixed pose (`stage 0.8 30 -20`),
each compared with the same capture without foveation. A cell of the
table is a twelfth of the left eye's image each way; its number is how much
neighbouring pixels differ inside two-pixel blocks over how much they differ
across them: about 1 at full density, 0 where blocks were filled whole. `--`
is sky.

    foveation-high, left eye                      the right eye, mirrored
     --   --   --   --   0.91 0.99 1.03 0.97 1.00 1.03 0.37 0.00     0.00 0.00 0.95 1.03 1.00 1.04 0.97 1.02 0.00 0.00 0.00  --
     --   --   --  0.00  0.84 0.97 1.00 0.98 1.04 1.02 0.12 0.00     0.00 0.00 0.79 0.96 0.99 1.00 1.03 1.05 0.06  --   --  0.00
     --   --   --  0.00  0.80 1.04 1.01 1.02 1.01 0.98 0.33 0.00     0.00 0.00 1.23 0.98 0.94 1.01 0.99 1.04 1.03  --   --   --
     --   --   --  0.00  0.54 0.41 0.66 0.62 0.56 1.04 0.53  --      0.00 0.00 0.68 0.60 0.68 0.62 1.03  --   --   --   --   --
     --   --   --  0.00  0.00 0.00 0.00 0.00 0.00 0.00 0.00  --      0.00 0.00 0.00 0.00 0.00 0.00 0.00 0.00  --   --   --   --

(rows 5 to 9 of 12.) `foveation-low` keeps full density one or two cells
further out on each side and one further down. Under `foveation-flat` the
capture is the one without foveation: 0.03 % of its pixels differ from a
capture without foveation from another launch, where two launches without it
differ in 0.11 %. With the default, HIGH and dynamic, this light view is
drawn at full density too (0.15 % of its pixels differ): the runtime lowers
the level while the GPU has time to spare. The frame keeps its 42 lasting
framebuffers and 17 render passes from one second to the next.

### What it costs

Level 1's first wave with four archer towers, the eyes held at the seat
(`xr-hold`, `stage 0.9 35 0`), `fixed-levels`, 20 seconds a run, runs of the
two alternated. `App` is VrApi's GPU milliseconds and the clock the GPU ran
at (the runtime moves it within a level, so the next column is the same work
at 545 MHz); `stale` is late frames a second; `cpu_ms` and `worst_ms` are the
frame's own (`perf`).

| eyes | display | foveation | App ms (GPU MHz) | at 545 MHz | GPU% | stale/s | FPS | levels | cpu_ms | worst_ms |
|---|---|---|---|---|---|---|---|---|---|---|
| 1680×1760 | 72 Hz | off | 7.08 (500), 7.31 (492), 6.61 (545) | 6.49, 6.60, 6.61 | 0.59, 0.61, 0.55 | 0.00, 0.00, 0.05 | 72 | 4/3–4 | 3.44, 3.45, 3.63 | 7.8, 7.4, 7.3 |
| | | HIGH | 6.71 (545), 6.97 (542), 6.74 (545) | 6.71, 6.93, 6.74 | 0.56, 0.58, 0.56 | 0.05, 0.10, 0.15 | 72 | 4/3–4 | 4.08, 4.12, 4.16 | 8.3, 10.1, 8.4 |
| | | full-density map | 7.99 (492) | 7.21 | 0.66 | 0.05 | 72 | 4/3 | 3.73 | 7.5 |
| 2184×2288 (`eye-scale-1.3`) | 72 Hz | off | 8.90, 8.88, 8.83 (545) | the same | 0.72 | 0.00, 0.05, 0.15 | 72 | 4/4 | 3.48, 3.44, 3.37 | 7.0, 7.1, 7.1 |
| | | HIGH | 8.80, 8.99, 8.86 (545) | the same | 0.72 | 0.10, 0.14, 0.20 | 72 | 4/4 | 4.31, 4.39, 4.33 | 10.1, 9.8, 10.9 |
| | | full-density map | 9.68, 9.54 (545) | the same | 0.77 | 0.15, 0.15 | 72 | 4/4 | 3.69, 3.65 | 7.9, 8.0 |
| 1680×1760 | 90 Hz (`refresh-90`) | off | 6.58 (545), 6.84 (529) | 6.58, 6.64 | 0.69, 0.72 | 0.45, 0.40 | 90 | 4/3–4 | 3.05, 2.98 | 7.4, 6.6 |
| | | HIGH | 6.64, 6.64 (545) | the same | 0.70 | 0.80, 0.45 | 90 | 4/4 | 3.65, 3.60 | 8.0, 8.7 |
| 2184×2288 | 90 Hz | off | 8.10 (572), 8.10 (599) | 8.51, 8.91 | 0.82, 0.81 | 0.70, 0.65 | 90 | 4/4 | 3.02, 3.03 | 7.2, 6.9 |
| | | HIGH | 8.04 (620), 8.14 (626) | 9.14, 9.35 | 0.81, 0.82 | 1.05, 0.80 | 90 | 4/4 | 4.10, 4.08 | 10.6, 8.9 |

- **The GPU gains nothing.** A density attachment costs by itself: under the
  full-density map the frame is 0.6 ms longer at 1680×1760 and 0.75 ms at
  2184×2288. HIGH saves 0.3 to 0.5 ms and about 0.75 ms of that, and ends
  where the frame without foveation is, or a little over. At 90 Hz and
  2184×2288 the runtime ran the GPU faster under HIGH for the same
  milliseconds. Looking away from the island, all three are 1.2 to 1.4 ms.
  At 1x MSAA (`msaa-1`) the wave is 4.9 to 5.0 ms at 492 MHz with and
  without HIGH.
- **The CPU pays.** `cpu_ms` is 0.5 to 1.1 ms more under HIGH. It is the
  driver's, in `vkEndCommandBuffer`: 70 to 90 µs a frame without a map, 230
  to 320 µs under the full-density one, and under HIGH 480 µs looking at the
  sky, 580 µs at 1680×1760 and 900 µs at 2184×2288 (200 µs at 1x MSAA). The
  longest frame of a run is 1 to 3 ms longer.
- **Late frames** are no fewer: as many or a few more in every pair. At
  90 Hz there are 0.4 to 1 a second with and without foveation, while the GPU
  is at 70 to 82 %: they follow the frame's CPU time, not its GPU time.
- The fragments HIGH spares are a small part of this frame: 69 % more pixels
  (`eye-scale-1.3`) cost 2.3 ms of 6.6, and HIGH spares a part of the outer
  ones. With ordinary images every pixel is still written as the pass ends.

Not done: subsampled images (`VK_IMAGE_CREATE_SUBSAMPLED_BIT_EXT` on the
swapchain's images and the frame's MSAA attachments), which keep the coarse
tiles coarse in memory and leave the compositor to read them. They need the
swapchain made with the flag, the frame's own attachments made with it (a
second wgpu-hal patch), and another way to capture an eye, since a
subsampled image cannot be copied from. What they would save is not known
until tried: at best what the map costs now (0.6 to 0.75 ms here, if all of
it is the driver filling whole images) and a part of the store. The driver's
CPU time stays.

## Eye size and detail

A Quest's compositor warps each eye's image for its lens, so an image of
the recommended size (1680×1760 on a Quest 3) loses detail at a distance:
far tree outlines and the edges of far hexes stair-step. Each eye is
therefore 1.2 times that size on a Quest (2016×2112, `QUEST_EYE_SCALE` in
`gpu/openxr/src/session.rs`), drawn with foveation ("Foveation").

Measured in Hexguard, which also draws its models at full detail across the
whole table (its `COARSE_FROM` and `PROP_COARSE_FROM` were three times
nearer), development builds. `App` is VrApi's GPU milliseconds a frame,
`at 545` the same work at 545 MHz (the runtime moves the clock), `stale` late
frames a second.

Level 1, five archer towers mid-wave, held at `stage 0.9 35 0`, 20 or 30 s
a run. The level is bound by its geometry, so it takes larger eyes easily:

| eyes | shadow | foveation | App ms at 545 | GPU% | stale/s |
|---|---|---|---|---|---|
| 1680×1760, coarse levels sooner | 1024² | off | 6.64 | 0.61 | 0.00 |
| 2184×2288 | 2048² | off | 9.75, 9.86, 10.28, 10.11 | 0.78–0.79 | 0.13–0.30 |
| 2352×2464 | 2048² | off | 10.41, 10.38 | 0.82 | 0.20, 0.27 |
| 2016×2112 | 2048² | dynamic | 8.60 | 0.81 | 0.13 |

The town with every ring bought is bound by its pixels when the head leans
in. Held at `stage 0.6 45 90` (0.6 m from its centre, 45° down, from the
side: the dearest view found), 12 to 20 s a run:

| eyes | shadow | foveation | App ms | at 545 | GPU% | stale/s | FPS |
|---|---|---|---|---|---|---|---|
| 1680×1760, coarse levels sooner | 1024² | off | 9.30 | 10.92 | 0.79 | 0.00 | 72 |
| 1680×1760 | 2048² | off | 11.27 | 13.23 | 0.93 | 0.00 | 72 |
| 2352×2464, coarse levels sooner | 1024² | off | 13.87 | 16.29 | 0.94 | 11.75 | 61 |
| 2352×2464 | 2048² | off | 16.19 | 19.01 | 0.95 | 21.67 | 53 |
| 2352×2464 | 2048² | HIGH | 13.14 | 15.43 | 0.94 | 12.50 | 63 |
| 2352×2464 | 2048² | off, 2x MSAA | 13.24 | 15.55 | 0.94 | 11.92 | 61 |
| 2352×2464 | none | off | 14.28 | 16.77 | 0.96 | 14.42 | 59 |
| 2184×2288 | 2048² | dynamic | 12.49 | 14.67 | 0.95 | 7.42 | 69 |
| 2016×2112 | 2048² | dynamic | 11.31, 11.28, 11.31 | 13.28, 13.24, 12.00 | 0.93 | 0.00, 2.67, 1.00 | 72 |
| 2016×2112 | 1024² | dynamic | 10.81 | 12.13 | 0.90 | 0.15 | 72 |
| 1848×1936 | 2048² | dynamic | 10.82 | 12.71 | 0.90 | 0.10 | 72 |

- Frames turn late from about 11.3 ms of the app's GPU time, not 13.9: the
  compositor takes the rest.
- At 2016×2112 with a 1024² shadow and foveation the town keeps 72 Hz at
  every view tried (0.6 to 1.2 m, 20° to 45° down, front and side), with
  0.0 to 0.35 late frames a second, and has about 0.5 ms to spare at the
  dearest. The shadow stays 1024² (`profile::SHADOW_RESOLUTION`): 2048² is
  crisper but takes that margin.
- The eye captures from the seat show smoother tree outlines, hex edges and
  villagers at the table's far edge with larger eyes, and the towers' and
  props' full models at full detail.

`eye-scale-<k>`, `lod-bias-<k>` and `sun-shadow-<n>` ("Debug switches")
measure other choices without a build. A frame that resized its eyes as its
GPU time moved (rendering into part of the swapchain's image) would let a
light view take larger eyes than the town's dearest one; it is not done.

## Sound

The game canvas's sounds (`world.play`) play through AAudio
(`game/audio/src/android.rs`): one shared low-latency stereo float stream,
opened at the first live frame, paused while the app is hidden. Until
November 2026 the audio crate had no Android output, so a headset game was
always silent. `adb logcat -s exact-audio` shows the stream when it opens
(`game audio: AAudio stereo float at 48000 Hz, 96 frames a burst, …`) or
why it could not.

## Controllers

The headset's controllers are input like any other device: the host reads
them, the canvas gets an event, the world's next tick reads it from `Input`.
Nothing in a game calls OpenXR, so a run with hands replays and saves as any
run does.

**The host** (`gpu/openxr/src/controls.rs`). With the session it makes one
action set and attaches it: per hand an aim pose and a grip pose, the trigger
and the grip button (each as its travel and as pressed), the thumbstick and
its click, the two face buttons and the menu button. Bindings are suggested
for `/interaction_profiles/oculus/touch_controller` (Quest 2, 3, 3S and Pro
controllers answer to it) and for `/interaction_profiles/khr/simple_controller`
(select as the trigger, menu, the two poses) as the fallback. Each frame,
after `xrLocateViews`, it syncs the actions, locates both hands' poses and the
head (the `VIEW` space) in the frame's reference space at the predicted
display time, and delivers one `InputEvent::Xr` to the canvas before the
world advances (`gpu_input_xr`, which takes the input as
`exact_gpu::XR_INPUT_FLOATS` numbers), stamped with the last frame's time so
the next tick takes it. A frame equal to the last sends nothing. Without focus
(the system menu) the runtime reports every action inactive, which arrives as
both hands inactive with nothing held. The log says which profile each hand
took and when a hand comes and goes (`adb logcat -s exact-xr | grep
controllers`).

**The event** (`gpu/src/xr_input.rs`, `exact_gpu::XrInput`): the head's pose
and whether it is tracked, and for each hand `active` (a controller is
there), `tracked`, `aim` and `grip` poses (position in metres and a unit
quaternion, in the session's reference space; a pose points along its −Z),
`trigger` and `squeeze` in 0–1, `stick` (+x right, +y forward) and `buttons`,
bits of `xr_input::button` (`TRIGGER`, `SQUEEZE`, `PRIMARY` A or X,
`SECONDARY` B or Y, `MENU`, `STICK`); `recenters`, the runtime's
`XrEventDataReferenceSpaceChangePending` events counted since the session
began; and `passthrough`, whether the session can show the real room.

**The world** (`game/engine/src/input/xr.rs`):

```rust
fn tick(world: &mut World, input: &Input, args: &Args) {
    let right = input.xr().hand(XrHand::Right);          // XrController
    if right.active && right.tracked {
        let stage = Self::xr_stage(world, args);
        let (origin, direction) = right.aim.ray();       // reference space
        let (o, d) = stage.ray_to_world(origin, direction);
        // ... cast o + d·t into the world; place a hand at
        // stage.to_world(right.grip.position)
    }
    if input.xr_pressed(XrHand::Right, XrButton::Trigger) { /* this tick only */ }
    let turn = right.stick.x;                            // and right.trigger, right.squeeze
}
```

`Input::xr()` is the latest state (`XrInput`: `head`, `head_tracked`,
`hands`, and `recenters`, which grows each time the runtime moves the
reference space under the person: the Meta button held. A game that placed
its world about the person's head places it again when the count changes); `xr_pressed` and `xr_released` are the edges since the last tick;
`XrController::down` is held. The state is also the world resource `XrInput`
(saved and hashed, absent in a world no headset reported to), and
`Sim::xr(input)` queues one in a test. Within a tick a later frame that
pressed and released nothing replaces an earlier one, as a pad's sticks do.

`XrStage` takes the reference space into the world and back (`to_world`,
`to_reference`, `ray_to_world`, `rotation_to_world`), and moves under the
hands: `dragged(from, to)` keeps the world point that was in one hand in it,
`pinched([a0, b0], [a1, b1], bounds)` turns the world about +Y, sizes it and
moves it so both held points stay in their hands. A game keeps the placement
it arrives at in its own world and answers `Game::xr_stage` from it
(Hexguard: `logic/src/xr.rs`).

Drawing the hands is the game's: an entity whose transform is the stage's
inverse (`position: stage.to_world(Vec3::ZERO)`, `rotation:
stage.rotation_to_world(Quat::IDENTITY)`, `scale: 1 / stage.scale`) is the
reference space in the world, and a child placed at a grip pose is in the
hand. A tick's poses reach the picture late and interpolated, as every
transform does, by 5 to 14 ms that change each frame (60 Hz ticks on a 72 Hz
display), so a hand drawn from them trails and shakes. `XrHeld`, written from
`Game::present`, draws an entity and everything under it at the pose located
for the frame itself, with its eyes:

| | |
|---|---|
| `XrHeld::Grip(hand)` | rigid with the grip: the controller, a thing held |
| `XrHeld::Aim(hand)` | rigid with the aim: its ray |
| `XrHeld::Carried(hand)` | goes where the grip goes, turned as its ticks turn it: a panel over the hand |
| `XrHeld::Landing { aim, carried }` | the mark where an aim lands: on the frame's ray, in the plane its tick laid it in, which the `carried` hand moves |

The tick still places each of them, from the same pose; the frame keeps its
place relative to the hand and moves the hand. Gameplay, saves and hashes see
only the ticks. `Sim::frame_xr` is the report a frame reads.

**Vibration.** The same action set has a haptic action bound to each
profile's `/user/hand/{left,right}/output/haptic`. A canvas asks for a pulse
by posting `exact:haptics {"xr":{"hand":"right","amplitude":0.6,"seconds":0.03,"frequency":0}}`
from `Surface::messages`; after each frame the host drains the module's
requests (`gpu_xr_haptics`) and plays each on that hand (`gpu/README.md`,
"A module's own haptics"). A runtime that refuses a profile's haptic binding
gets the profile again without it.

### Driving the controllers without hands

A debug stand-in, in any build, for hands nobody has (a headset on a desk, a
scripted check with the eye capture below): the artifact looks about six times
a second for a file named `xr-input` in the app's external files directory,
takes its lines as a script and removes it. A hand the script posed or
pressed stays the script's, held where it was left, until the script
releases it; hands it never named stay the tracked ones. Each new file's
steps queue after those still pending.

    D=/sdcard/Android/data/<package>/files
    adb shell "echo 'right point 0.25 1.25 -0.25  0 0.85 -0.9' > $D/xr-input"
    adb shell "echo 'right click trigger' > $D/xr-input"
    adb logcat -s exact-xr | grep xr-input      # `xr-input: 1 lines taken`, or what it refused

One step a line (or between `;`); `#` starts a comment. Positions are metres
in the reference space (the floor where the app started, +Y up, −Z ahead).

| step | effect |
|---|---|
| `<hand> aim <ox oy oz> <dx dy dz>` | the hand (`left`, `right`) at the origin, pointing along the direction; its grip there too |
| `<hand> point <ox oy oz> <tx ty tz>` | the same, pointing at a target point |
| `<hand> grip <px py pz> <fx fy fz> [<ux uy uz>]` | the grip pose alone: its −Z along `f`, its +Y toward `u` |
| `<hand> <button> down` / `up` | `trigger`, `squeeze`, `a` `x` `primary`, `b` `y` `secondary`, `menu`, `stick` |
| `<hand> click <button>` | down, 8 frames, up, 8 frames |
| `<hand> stick <x> <y>` | the thumbstick, each in −1..1 |
| `head <px py pz> <fx fy fz>` | the head's pose as the canvas hears it (the eyes still draw from the tracked head, or from a capture's fixed pose) |
| `<hand> release`, `head release`, `release` | back to tracking |
| `wait <frames>` | let that many frames pass |
| `message <text>` | post text to the canvas, as Contract's `postMessage` |
| `recenter` | count a recenter (`XrInput::recenters`), as the runtime does when the Meta button is held; the poses stay where they are, so script a `head` first to stand somewhere else |

A wrong line refuses the whole file, by line. `gpu/openxr/src/script.rs`
(`Injector`) holds the grammar and its tests; nothing runs until the file
appears.

## Passthrough

A game can stand its world in the player's real room: a tabletop game on the
real table.

```rust
fn xr_passthrough(world: &World, args: &Args) -> Option<f32> {
    args.room.then_some(1.0)   // Some(k): the room at k of its brightness
}
```

`Game::xr_passthrough` is read each stereo frame. `None`, the default, keeps
the game's sky. `Some(k)` shows the room wherever the world drew nothing, at
`k` of its brightness: 1 as the cameras see it, 0 black. The next frame
follows a change, so a setting switches it while the game runs, and a `k`
that eases is a fade or a dusk. `Input::xr().passthrough` says whether the
headset can show the room. Where it cannot, the hook is not read and the
game keeps its sky: a game hides its setting on that flag.

**The frame** (`game/render`, `FrameInput::passthrough`). The forward pass
clears to no colour and an alpha of `1 − k`, and draws no sky. Nothing else
changes: opaque draws write alpha one, every blend composes alpha over what
is there, and the MSAA resolve averages colour and alpha alike. The eye's
layer therefore holds premultiplied colour and the world's coverage: one
where the world is solid, part along its edges and under what blends, and
`1 − k` where it left the room open. Only a direct frame holds it, which a
multiview stereo frame always is. A frame drawn an eye at a time (no
`MULTIVIEW`) with soft particles goes through an HDR image: it stays opaque
with its sky, and the surface says which it drew (`Surface::xr_passthrough`,
`Renderer::saw_through`).

The room replaces the sky's picture, not its light: the scene is lit by the
game's `Environment` as before, fog still fades to its own colour, and water
mirrors the game's sky and hides the room by its own opacity. Whatever the
game drew in place of a sky (clouds, a dome of stars) it removes itself.

**The host** (`gpu/openxr/src/passthrough.rs`) shows the room by the first
of two routes the runtime has, and says so in the log (`passthrough: …`):

- `XR_FB_passthrough`, where the extension is offered and
  `XrSystemPassthroughPropertiesFB::supportsPassthrough` is set (a Quest). A
  frame drawn for the room is submitted as two layers: a full-view
  passthrough layer (`XrCompositionLayerPassthroughFB`), then the projection
  layer with `XR_COMPOSITION_LAYER_BLEND_TEXTURE_SOURCE_ALPHA_BIT` and without
  `UNPREMULTIPLIED_ALPHA`. The feature and its layer are made and started at
  the first such frame, paused once 144 frames in a row have not asked (the
  cameras' processing stops), and started again at the next that does. After
  `XrEventDataPassthroughStateChangedFB` with `REINIT_REQUIRED` they are made
  again; with `NON_RECOVERABLE_ERROR` the session has no passthrough.
- The `ALPHA_BLEND` environment blend mode, where the runtime lists it for
  the stereo view configuration: the same projection layer and flag, and
  `xrEndFrame` with that mode.

With neither, or once the runtime refuses a call or a frame over the room,
`StereoTarget::passthrough` and `XrInput::passthrough` are false and every
frame is opaque. The module export `gpu_xr_passthrough` tells the host, after
each frame, whether the canvas drew it for the room; any other frame is
submitted opaque, alone.

The debug eye capture writes colour only, so a frame over the room is
captured as the world on black, at any `k`. The `no-passthrough` debug
switch makes the session answer as a runtime with no passthrough does.

### Late frames and the CPU level

A frame the game finishes late is shown as the frame before it, reprojected
for the head's turn but not for its movement. Under a game's own sky that
passes unseen. Over the real room the world hitches against furniture that
stays smooth, whenever the head is moving.

Left to itself a Quest 3 runs the app at CPU level 2, and in a busy scene
about two frames a second are late. The session therefore asks for the
sustained-high CPU level when it begins (`request_levels`,
`gpu/openxr/src/session.rs`); the GPU's level is left to the runtime.
Passthrough itself costs the app no frames.

Hexguard on a Quest 3, level 3 mid-wave, the eyes held at the seat, 108
seconds a run (VrApi's `Stale` and `App`; `tools/xr/bench.mjs wave` in the
game, December 2026):

| | stale frames | lowest fps | app GPU ms | levels CPU/GPU |
|---|---|---|---|---|
| the runtime's levels (`dynamic-cpu`), the room shown, two runs | 256, 232 | 66 | 7.2 | 2–3/2–3 |
| the runtime's levels, no passthrough | 221 | 67 | 7.3 | 2–3/2–3 |
| CPU sustained high (the default), two runs | 27, 68 | 70 | 6.1–6.8 | 4/3–4 |
| GPU sustained high alone | 288 | 66 | 6.7 | 2–3/3 |
| both sustained high (`fixed-levels`), two runs | 35, 44 | 71 | 6.4 | 4/3–4 |

Naming the frame's thread to the runtime
(`XR_KHR_android_thread_settings`, `RENDERER_MAIN`) moved none of these.
What the higher CPU level costs in battery and heat is not measured.

## Build, install, run

Toolchain (once): the Android SDK with platform 37.2, build-tools 37.0.0 and
an NDK, a JDK 17+ (`JAVA_HOME`), `rustup target add aarch64-linux-android`
and the Android Hermes bundle; `bun scripts/exact.mjs setup --check
--platform android` names what is missing.

Headset: developer mode on (the Meta Horizon app on a phone), connected over
USB, the computer allowed (`adb devices` lists it).

    bun exact.mjs android            # build, install on the headset (--release: optimized)
    adb shell am start -n <package>/dev.exact.app.MainActivity

The package is `host.android.id`, else `app.id` (`com.exact.hexguard`). Put
the headset on (the proximity sensor pauses a session nobody wears; `adb
shell am broadcast -a com.oculus.vrpowermanager.prox_close` keeps it awake
for a while without wearing it). It is also in the headset's library under
Unknown Sources.

## PC VR on Windows

PC VR is a very early preview for x64 Windows. The OpenXR artifact uses
the system's active runtime, which must support `XR_KHR_vulkan_enable2`.
Testing covers Virtual Desktop's VDXR runtime and a Meta Quest 3.

- Opting in: app.json `"host": {"windows": {"xr": "openxr"}}`. `bun exact.mjs
  windows` then also packages `exact_openxr.dll` (built in exact2's workspace,
  `scripts/windows-openxr.mjs`), the Khronos loader `openxr_loader.dll`
  (`openxr_loader_windows-<version>.zip` from Khronos's GitHub release, the
  version and sha256 pinned in `OPENXR_LOADER_WINDOWS`, cached under
  `~/.cache/exact/openxr-loader`) and `<name> VR.cmd`.
- Launching: `<name>.exe --vr` (what `<name> VR.cmd` runs), or `EXACT_XR=1`.
  Without either the artifact is never loaded and the game is the ordinary
  flat one, on its ordinary device.
- Opening (`host/painted/src/surfaces/headset.rs`, `xr_open`): before the GPU
  module makes its device, the host loads the artifact from beside the
  executable; it loads the loader beside it, makes an OpenXR 1.1 instance (1.0
  where the runtime refuses 1.1) and asks for the head-mounted system. When
  the OpenXR host cannot open the runtime or find a headset, a dialog shows
  the reason and offers Retry or Cancel. Cancel opens the flat game.
  The device is then made through the runtime exactly as on a Quest
  (`XR_KHR_vulkan_enable2`, Vulkan 1.1, multiview and multisample array where
  the GPU has them); a runtime that refuses the device leaves the window its
  ordinary one (`gpu/src/native.rs`).
- Frames: while a session exists the Windows event loop calls `xr_render`
  each turn (`Presenter::headset_frame`, under `ControlFlow::Poll`;
  `xrWaitFrame` paces it), whether or not the window shows, and also during
  a native modal loop (a drag of the window) on its timer. The headset's
  canvas ticks there; what it publishes and posts reaches the page there too.
  The window keeps processing keyboard and mouse input. It pauses painting
  while the headset has focus so desktop drawing cannot delay headset
  frames. When the session ends or is lost, the canvas follows the
  window's visibility and focus again.
- Known limitation: in a Quest 3 USB disconnect test, VDXR kept the
  OpenXR session focused after the headset client stopped. In this case,
  close the game and launch it again without `--vr` to play in the desktop
  window.
- Display rate: 90 Hz through `XR_FB_display_refresh_rate` where offered
  (VDXR offers it), else the runtime's.
- Controllers: Touch Plus (`/interaction_profiles/meta/touch_plus_controller`
  on a 1.1 instance, or `XR_META_touch_controller_plus`'s) gets the same
  bindings as Touch, suggested first; Touch and the simple controller follow.
  VDXR always reports a Quest's controllers as Touch.
- Log: `xr\exact-xr.log` beside the executable (`EXACT_XR_DIR` moves the
  directory; it is also where `xr-debug`, `capture`, `xr-hold` and `xr-input`
  are read and eye captures written, as the app's files directory is on a
  Quest), and standard error (`<name> VR.cmd` keeps it in `xr\launch.log`).
  The lines are a Quest's, plus the runtime, OpenXR version, headset, each
  eye's recommended size and samples, and at the first frame one summary:
  `PC VR: Vulkan via <runtime>, headset <name>, eyes <w>x<h> (2 layers),
  display <rate>, stereo <mode>` (the mode ends in the sample count, as
  `multiview-direct-4x`). `EXACT_XR_DEBUG` adds debug switches.

## Debugging

- `adb logcat -s exact-xr` (the artifact's lines): the runtime, the device, the
  swapchain, every session state, `first frame submitted`, and once a second
  `perf mode=… fps=… cpu_ms=… encode_ms=… worst_ms=… wait_ms=… skipped=…`
  (`mode` how the canvas drew its stereo frames, `multiview-direct-4x` or
  `per-eye-…`, with `+fdm` after it under the runtime's density map
  ("Foveation"), and `stereo frames draw …` when it changes; `cpu_ms` from
  `xrBeginFrame` to `xrEndFrame`, `encode_ms` the canvas's stereo draw,
  `wait_ms` the time in `xrWaitFrame`).
- `adb logcat -s VrApi` adds Meta's own per-second line (`FPS=…`, `Prd`,
  GPU and CPU levels, `GPU%`, stale frames).
- `adb exec-out screencap -p > frame.png` captures the compositor's view (one
  eye's distorted image, both eyes side by side on some builds).

## Seeing what the headset shows (eye capture)

A debug capture of what the app itself draws, in any build (release
included), without Meta's capture service (which uploads to the account):
the artifact looks about twice a second for a file named `capture` in the app's
external files directory, and when it appears the next drawn stereo frame's
two swapchain layers are read back and written beside it as PNGs (8-bit RGB,
uncompressed, about 9 MB an eye at 1680×1760). Nothing happens, and nothing
is read back, until the file appears. The image is the layer the app hands
the compositor, before lens distortion and reprojection: what each eye sees,
undistorted.

    D=/sdcard/Android/data/<package>/files      # e.g. com.exact.hexguard
    adb shell "echo head > $D/capture"          # the next frame from the tracked head
    adb shell "echo stage > $D/capture"         # from a fixed pose looking at the stage
    adb shell "echo 'stage 0.8 30 -20' > $D/capture"   # distance m, pitch ° down, yaw °
    adb shell "echo 'look 0 1.4 0  -0.3 1.1 -0.6' > $D/capture"   # an eye point, looking at a target
    adb logcat -s exact-xr | grep capture       # `capture <n> (…): <left> <right>`
    adb pull $D/eye-1-left.png; adb pull $D/eye-1-right.png

- `head` (or an empty file) waits for a tracked head: a headset nobody wears
  shows nothing, so it waits until someone does.
- `stage [distance [pitch [yaw]]]` replaces the head for that one frame with
  a fixed pose: looking at the stage's centre (`XrStage::position`, which the
  canvas reports through `Surface::xr_focus`) from `distance` metres (0.6),
  `pitch` degrees down (40), turned `yaw` degrees about +Y (0: from the
  player's side), eyes 64 mm apart, each eye's field of view as the runtime
  reports it. It draws whether or not the head is tracked, so it works with
  nobody wearing the headset, as long as the session runs (the proximity
  sensor pauses it: `adb shell am broadcast -a
  com.oculus.vrpowermanager.prox_close` keeps it running for a while). The
  compositor shows that one frame too, so someone wearing the headset sees a
  one-frame jump.
- `look <ex ey ez> <tx ty tz>` is the same fixed head standing at a point of
  the reference space and looking at another: a close look at what is not
  the stage's centre (a panel over a hand, a controller, one tile).
- Captures are numbered from 1 in each process (`eye-<n>-left.png`,
  `eye-<n>-right.png`) and overwrite an earlier process's of the same number.
  The artifact removes the trigger after reading it; where it cannot, the same
  file is not taken twice (write it again to take another).
- Three seconds into a session (the 216th stereo frame) the canvas also logs
  its world once, under the `exact` tag: `xr state: args [...] tick=…
  entities=… assets loaded=… pending=… failed=… prepared=… models=…
  resident_models=…; last frame mode=… draws=… instances=… triangles=…;
  stage …; journal: …` (the last journal lines), so a state problem shows in
  the log without a picture.

### Holding the head still

For measurements that must see the same picture run after run (a headset on
a desk, a benchmark): a file named `xr-hold` in the same directory, holding
`stage …` or `look …` as the capture trigger takes them, makes every frame
draw from that fixed pose until a later `xr-hold` says `head` or `release`.
The artifact looks for it as often as for the capture trigger, removes it and
logs `hold: …`. Like a capture's pose, a held one draws whether or not the
head is tracked; the compositor shows it as it shows any frame.

    adb shell "echo 'look 0 1.4 0  0 0.85 -0.9' > $D/xr-hold"
    adb shell "echo release > $D/xr-hold"

`gpu/openxr/src/pose.rs` holds what needs no headset (the trigger's grammar,
the fixed pose, the PNG writer, with their tests); `gpu/openxr/src/capture.rs`
(`Capture`) polls, reads the layers back through the module
(`gpu_read_stereo`) and writes.

### Debug switches

A file `xr-debug` in the same directory holds whitespace-separated switches
the artifact reads once, when it makes the device (relaunch the app after
changing it; `adb shell rm $D/xr-debug` turns them all off). The log names
them (`debug switches: …`) and the `device …` line says what was granted.
They exist to bisect a picture that is wrong on the headset only:

| switch | effect |
|---|---|
| `no-multiview` | no `MULTIVIEW`: stereo frames draw each eye on its own |
| `no-first-instance` | no `INDIRECT_FIRST_INSTANCE`: culled draws select their list by a dynamic offset |
| `no-indirect` | the game renderer draws every list directly (`Cull::direct`): no GPU cull, no indirect draws, finest levels only |
| `no-merge` | each culled group is its own `draw_indexed_indirect` (no multi-draw runs) |
| `cull-pass-all` | the GPU cull keeps everything in every view (its frustum test passes all) |
| `vk13` | the runtime makes the Vulkan instance at 1.3 rather than 1.1 |
| `swap-color-only` | the swapchain is made for colour attachment only (no sampled or copy usage; the eye capture then cannot read it) |
| `no-passthrough` | the session has no passthrough: every frame is opaque and the canvas is told the room cannot be shown |
| `no-foveation` | no fragment density maps: the device is made without the extension, the swapchain is the plain one and no render pass has a map ("Foveation") |
| `foveation-low`, `foveation-medium`, `foveation-high` | that foveation level, held: the runtime does not lower it while the GPU has time to spare (without one: HIGH, dynamic) |
| `foveation-flat` | the maps are lent and the device latched, but every pass draws under the device's own full-density map: the picture without foveation at the cost of a density attachment |
| `refresh-90` | the session asks for 90 Hz, not 72 |
| `page-panel` | the app's page shows on a panel in the headset (below) |

#### The page on a panel

`page-panel` is an experiment (a Quest, and PC VR on Windows below). It shows the app's Contract page,
menus and dialogs included, on a panel, at first an upright one 1.5 m wide and 1.5 m
ahead of where the app started: a quad layer over the game's frame (`gpu/openxr/src/panel.rs`).
After each frame Android draws in the app's window, it draws what the panels show of
the same views into the layer's surface (`Immersive.kt`, `XR_KHR_android_surface_swapchain`).
It draws them just after the session hands a frame to the runtime (`Immersive.pageFrame`).
A picture drawn at another moment can keep the GPU busy when the game's next frame is
due, and that frame is then late. On a Quest 3, during a wave with the tactical map on a
panel, five frames a second were late that way. Drawn after each frame, none are.

On Windows (PC VR) there is no Android to draw the page, so the painted host does
(`gpu/openxr/src/page.rs`, `host/painted/src/surfaces/headset.rs`):

- The panel's pictures are ordinary swapchains (`R8G8B8A8_SRGB`, else
  `B8G8R8A8_SRGB`), the pointer's filled once from a dot drawn in Rust.
- Each turn of the window's loop, the host asks the artifact what is wanted
  (`xr_page`: the page's size, 2560 by 1440 pixels at 2 a CSS pixel, so 1280 by
  720 CSS pixels as on a Quest, and the part the panels show). It lays the page out
  at that size, gives it what the controllers did as a finger (`xr_page_points`:
  the trigger presses, the thumbstick scrolls 600 CSS pixels a second under the
  pointer), and runs the page's frame.
- A VR launch paints with vello on the GPU (`EXACT_PAINTER` still overrides). The
  first time a panel wants the page, the painter moves to the headset's own Vulkan
  device. The host asks the artifact which device the GPU module draws on
  (`xr_page_device`, the module's `gpu_vulkan_device`) and makes a second wgpu
  device over the same `VkDevice` and queue (`host/painted/src/gpu/shared.rs`).
  Vulkan lets one thread at a time use a queue. The window's thread draws the
  headset's frames and paints the page in turn, so nothing else is needed.
- When the page changed, or the panels show another part of it, the host paints it,
  at most 30 times a second. It asks the artifact for the next image of the page's
  swapchain (`xr_page_target`), vello renders the frame into its own texture, and one
  draw copies the part shown into the image (`host/painted/src/gpu/panels.rs`). The
  host then hands the image back (`xr_page_filled`), and the runtime shows it from
  the next frame. No pixel passes through the CPU. Every image gets the whole part
  shown, so it does not matter which comes next. The page is clear where it paints
  nothing (`Painter::clear_page`).
- The draw also puts the colour as the compositor blends it. Vello's frame keeps
  each pixel's colour apart from its alpha, as sRGB values. A compositor takes a
  layer's colour as premultiplied and blends in linear light. Shown as it is, a glow
  or a soft edge adds its whole colour whatever its alpha, and comes out as a bright
  halo. The draw decodes each colour to linear light and multiplies it by its alpha.
  The sRGB image encodes it again as it stores it. Opaque pixels are unchanged, all
  256 values of a channel (`a_frame_goes_into_the_headsets_image_on_its_own_device`
  checks it on a real device).
- A painter that is not vello on that device still works: one that `EXACT_PAINTER`
  chose, or vello when the device could not be wrapped. Its frame is read back and
  handed over (`xr_page_picture`), and the artifact copies the part shown into the
  image through the GPU module (`gpu_xr_upload`). Vello's read-backs do not wait for
  the GPU then (`Backend::latent_readback`): a picture is the newest one the GPU has
  finished, one or two behind. Vello's pixels keep colour apart from alpha, so the
  layer says so (`XR_COMPOSITION_LAYER_UNPREMULTIPLIED_ALPHA_BIT`) and the runtime
  multiplies.
- While the page is on the panels the window does not draw: the page is laid out for
  the panels, not the window. Once no panel wants it, the window draws it at its own
  size again, read back from the same device.
- `page-shot` writes the 60th picture as `page.png` beside the log, as the
  compositor would show it over magenta. `page-scale-<k>` paints the page at `k`
  pixels a CSS pixel (1 to 3) in place of 2. `page-readback` keeps the page on the
  painter's own device, read back and handed over, to compare.

What a picture costs the window's thread, which is the headset's too. Measured on an
RTX 4080 SUPER with VDXR and a Quest 3 at 90 Hz, on the menu, whose Play button glows
(about 26 pictures a second, one every turn the cap allows):

| the page's picture | each picture |
|---|---|
| painted on the CPU, 3200 by 1800 | 95 ms |
| vello on its own device, read back and waited for | 8 to 10 ms, and 1.5 to 2.5 ms to copy |
| the same, read-backs that do not wait (`page-readback`) | 3.6 ms, and 1.5 ms to copy |
| vello on the headset's device, drawn into the image | 0.8 ms for the page's walk, and 0.7 ms to render and draw |

Three runs of 47 s, one after another, the head held at one place:

| | frames a second (median) | seconds at 85 or more | `wait_ms` (median) | `worst_ms` (median, largest) |
|---|---|---|---|---|
| drawn into the image | 87.3 | 57 % | 8.1 | 27.5, 101.6 |
| read back (`page-readback`) | 84.0 | 43 % | 4.8 | 30.9, 101.2 |
| no panels | 80.7 | 41 % | 8.9 | 28.6, 101.8 |

- `wait_ms` is the time the thread has left in each frame. Drawn into the image,
  the page takes 0.8 ms of it, where read back it took 4.1.
- The headset lay idle on a desk. Virtual Desktop halves its rate now and then and
  stalls a frame for up to 100 ms, with or without panels, so the frame rate and
  `worst_ms` say little about the page.
- In a level the page changes about once a second, so it costs next to nothing.
- `what_a_picture_costs_drawn_and_read_back` times the three GPU ways on one device
  with no headset (`cargo test -p exact-painted --lib gpu::panels -- --ignored
  --nocapture`). A 2560 by 1440 picture of 300 shapes took 0.5 ms drawn into the
  image, 4 ms read back and waited for with 1.5 ms to upload, and 6 ms read back
  without waiting with 1.5 ms to upload (an unoptimized test build).

What the headset shows, from `adb exec-out screencap -p` with Virtual Desktop in
front (the Quest's own display, the menu's panel about 1300 of its pixels wide):

- The glow round the Play button is a soft fade. Before, `page.png` showed it as a
  white blob with a hard edge. Rounded corners have no fringe, light or dark.
- The page's size hardly matters. At 1, 1.5, 2 and 2.5 pixels a CSS pixel the same
  small text is as sharp, within 6 % by its mean gradient, and what limits it is
  Virtual Desktop's stream. The page stays at 2, as on a Quest. A hand's panel is
  nearer the eye and uses more of it.
- VDXR has no `XR_FB_composition_layer_settings`, so no layer is supersampled.
  It makes a swapchain with mip levels, but its compositor reads only the first:
  levels painted red never showed. The page's swapchain has one level.

- A controller pointed at a panel is a finger on the page, and the trigger presses. A dot
  shows where the ray lands. The dot is a quad layer of its own, which the session places
  from the hand's ray each frame. It keeps up with the hand, and a hand that moves over
  the page does not make the page draw again. The page hears what the finger does (a
  press, a drag or a push of the stick), not where it hovers.
- A trigger pull on a plain button is its tap, at once. A button is plain when no
  scroller, drag, text field, hosted view or long press is under the finger
  (`Native.under`). The page does not wait for the trigger's release, as it would wait
  for a finger to lift. On anything else, the press lasts until the trigger is released.
- Its thumbstick scrolls the list it points at, the faster the further it is pushed.
  The game hears neither the trigger nor the stick of a hand pointed at a panel
  (`gpu/openxr/src/pointer.rs`). A trigger pulled on a panel stays the panel's until it
  is released, even when the press closes that panel.
- The page is as opaque as the app paints it. Once it is on the panel the canvas
  hears the message `exact:xr {"page":true}`, so that the game can tell the app to
  paint no background.
- The page is laid out and painted at twice the display's density, its text and its
  pictures alike: 1280 by 720 CSS pixels in 3200 by 1800 on a Quest 3. The upright
  panel then has about 60 pixels a degree, and one 23 cm wide held in the hand about
  50, where the display shows 25: the compositor takes the page down to the display
  and never up
  ([Compositor layers](https://developers.meta.com/horizon/documentation/native/android/os-compositor-layers/)).
  Measured on a Quest 3, small text is soft at the display's own density, and 2.5
  times it shows no more. A view Android measures itself keeps the display's density.
- Up to two of the page's pixels to one of the display's, the compositor's own filter
  is the sharpest. Past that, as on the upright panel, the layer asks for supersampling
  (`XR_FB_composition_layer_settings`): the compositor's own filter would skip pixels
  there and break edges up, and supersampling a nearer panel would soften its text.
- The game takes the panel away by emitting `exact:xr {"page":false}`, and puts
  it back with `true`. Away, it costs nothing and takes no trigger.
- Or it says where the panel stands: `exact:xr {"page":{"hand":"left","at":[0,0.2,0],`
  `"turn":[0,0,0,1],"width":0.23,"from":[0,0.2],"part":[0.45,0.8]}}`. `at` is its
  middle, in metres from the grip of the `hand` that carries it (without one, in the
  reference space), `turn` a unit quaternion, and `part` how much of the page's width
  and height it shows, beginning `from` the top left (without it, there). The page is
  1280 by 720 CSS pixels on a Quest 3. A hand cannot point at a panel it carries.
- Or it asks for several places in a list (`{"page":[{…},{…}]}`). Each place is a quad
  layer drawn from the one page, and later places stand in front. A place with
  `"touch":false` is a picture. A ray stops on it and shows the dot, but the trigger
  stays the game's, so the game can pick what the ray points at, such as a map's tile.
  A place with `"ray":false` is a label: a ray passes through it, and no dot shows on it.
- The headset shows each panel between the places the game's last two ticks asked
  for, as far between them as the frame draws the world (`gpu_xr_tween`). A panel
  the game moves, such as one that turns toward the head, then moves at every frame,
  as the world does. Asked once a tick, it would stand still on one frame in six on
  a 72 Hz display, and step twice as far on the next. So a game asks once a tick,
  after the tick has placed its panels: two requests in one tick are taken for two
  ticks. A place that shows another part of the page, or is carried another way,
  is not moved between: it jumps there.
- A panel covers everything behind and in front of it: layers have no depth. A place
  with `"under":true` stands under the game's frame instead. The frame leaves a window
  where it stands, so what the game draws in front of it shows over it, such as a
  hand, or dots that move on a map. The page then need not be drawn again each time
  they move, and Android draws it a few dozen times a second at most. Only a direct
  frame keeps the alpha this needs (`Renderer::set_windows`). Under any other, the
  place is over the frame, as without `under`.
- A frame the runtime refuses with the panel is shown without it. After three the
  panel is given up, and the canvas hears `exact:xr {"page":false}`: its menus are its
  own to draw from there. (A Quest refuses a pose whose quaternion is a
  hundred-thousandth off a unit's length, so a place's `turn` is scaled to one.)
- A system alert or menu is a window of its own and is not on the panel.
- The eye capture does not have the panel, as the compositor adds it later.
  `adb exec-out screencap -p` does.

Measuring switches, which leave a part of the game renderer's frame out so
that what it costs shows as what its absence saves (never a fix: the picture
lacks that part): `skip-models` (the culled opaque models and primitives),
`skip-quads` (opaque quads), `skip-outlines` (outline hulls), `skip-sky`,
`skip-water`, `skip-translucent`, and `no-sun-shadow` (the immersive
profile drops the sun's shadow). `water-fullscreen` draws the water's
surface as the flat path does, a full-screen triangle that writes its depth,
rather than the plane's geometry (`game/render/src/water.rs`,
`Passes::raster`).

`fixed-levels` asks XR_EXT_performance_settings for the sustained-high GPU
level as well as the CPU's, which a headset session asks for by itself
("Late frames and the CPU level" below), so the runtime's dynamic levels do
not lower a lighter frame's clocks in an A/B pair. On a Quest 3 that holds
level 3 to 4 while the clock still follows the load within it; the game's
`tools/xr/bench.mjs --levels` also sets Meta's debug properties
(`debug.oculus.cpuLevel`/`gpuLevel`), which hold a level exactly.
`dynamic-cpu` leaves the CPU's level to the runtime, as the GPU's is.

`shadow-all-taps` turns off the sun filter's early-out: the immersive
profile's one fixed layer normally stops after the centre and four corner taps
of the receiver-plane filter when they agree (`shadow_sample.wgsl`).

A game can request 1×, 2×, or 4× MSAA through `Game::samples`. A native
Vulkan headset uses 2× when its colour and depth formats support it. The
renderer uses 4× if the two-sample format checks fail.

A game can set `Game::XR_MODEL_OUTLINES` to false to skip model outline
hulls in immersive frames. Use `show-xr-outlines` to restore them for a
comparison. `skip-outlines` takes precedence.

The `msaa-1` and `msaa-2` debug switches request one or two samples. If
both are set, `msaa-1` takes precedence. Check the `stereo frames draw`
line for the chosen sample count. `eye-scale-<k>` makes the
eye swapchains `k` times the recommended size (0.25 to 1.5, in place of the
Quest's 1.2; logged as `applied: eye-scale …`). `lod-bias-<k>` chooses
models' levels at `k` times the eye's distance in place of 3, and
`sun-shadow-<n>` makes the sun's layer `n`² (256 to the game's own size) in
place of 1024² (logged as `applied: lod-bias …`, `applied: sun-shadow …`).
`depth-prepass` draws the opaque depth first, inside
the forward pass, at any sample count (logged as `applied: depth prepass at
4x`). On the Quest 3 menu it cost +2.4 ms at 4x and +1.1 ms at 1x: the frame is
bound by geometry per bin, not by overdraw (the game's `artifacts/quest/perf/LOG.md`, phase 4).

What a frame applied is logged under `exact-xr` as `applied: …`: the skip
switches in force, and the sun filter's state (`sun shadow early-out true
(cascades 1, fixed box true, shadow-all-taps false)`) whenever it changes.

The artifact hands them to the GPU module (`gpu_debug_switches`), and
`exact_gpu::debug_switch(name)` reads them anywhere in the module.
With the state line the canvas also logs `xr cull: …`, the GPU cull's
indirect arguments for this frame read back (instances per view, the first
groups' `[index count, instances, first index, base vertex, first
instance]`) and whether each compacted camera slot is one of its group's.

## What the headset drew white (November 2026)

Hexguard on a Quest 3 showed only the sea, the sky and the white foam hexes
at the waterline: no tiles, keep, portal, props or towers, though the world
was level 1 with every asset loaded and the renderer counted 650 instances
a frame. What was missing was everything the game renderer draws through
its GPU cull (opaque models and primitives); what drew was what it draws
directly (the sky, the water's surface, translucent models such as the
foam).

The captures and switches above narrowed it: `no-indirect` drew the whole
island; `no-multiview`, `no-first-instance`, `no-merge` (and both
together), `cull-pass-all` and `vk13` did not; the cull's own output read
back correct (468 camera instances, sane `[index count, instances, first
index, base vertex, first instance]`, every compacted slot its group's);
the compacted lists drawn by direct draws showed the island; and indirect
draws from arguments the host wrote drew nothing either. So every indirect
draw was dropped after it left the renderer.

The cause: `wgpu::Instance::from_hal` (wgpu-core 30's
`Instance::from_hal_instance`) gives the instance `InstanceFlags::default()`,
which includes `VALIDATION_INDIRECT_CALL`, and `create_device_from_hal`
takes its flags from the instance. Every other host makes its instance with
`device::instance_flags()`, which leaves that validation out (the game
renderer writes its own arguments, valid by construction). On the headset
wgpu's validation pass ran before every render pass and rewrote each culled
draw as an empty one. The fix makes the headset's wgpu instance with the
module's flags (`gpu/src/vulkan.rs`, `make`).

With the island drawn, Hexguard's level 1 (the headset demo, seven towers,
the first wave) is GPU-bound on a Quest 3 under the immersive profile's
multiview direct 4x frames: VrApi `App=` 13–17 ms at GPU level 4 and
`GPU%=0.97`, so 48–62 Hz depending on the view (`no-indirect`, which draws
every finest level unculled, measured 62 Hz with the headset where it then lay). The earlier
72 Hz at 4–6 ms was a frame that drew no opaque geometry; holding 72 Hz is
work still to do.
