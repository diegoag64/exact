# canonical

Draws the scene's display list with `gpu/device`, giving the same pixels on every device. An app
chooses it; the platform's own drawing is the default (LLP 1172.023.007).

`lower` turns the list into a page of quads, glyphs and vector parts in device pixels. `Renderer` keeps the page
and draws it at any scroll position, and keeps each glyph and vector part it has drawn in an atlas. The host owns
the device and submits the frames. The renderer draws boxes, solid borders, clips,
upright text, pictures and vectors, and refuses a page with anything else.

The host says in `Pictures` which pictures it has and how large they are, and keeps the pictures
itself. `Renderer::wanted` names those near the screen, and the host gives the pixels of each, made
by `RasterKey::resample` on any thread. It says in `Vectors` what the build drew of each `svg`
element (`exact_vector::lower::lower_catalogue` for `Catalogue::Desktop`).

`Tiles` keeps a page as textures that the window system moves, and plans for each refresh which to
draw, which to show and which are free. A host calls `plan` for a refresh, submits its frame, shows
its layers and says when the GPU is `done`. It gives a submitted frame back with `reuse`, so that
the next one takes no new memory. `apple/src/layers.rs` is such a host, for Core Animation. A
window system that takes no textures is given whole frames, from `Renderer`.

`apple/` is the archive that a Mac or iOS app with `"renderer": "canonical"` links (D11, D15).
`include/Canonical.h` is all that the hosts call. Their side is `host/macos/swift/Canonical.swift`
and `apple/swift/Canonical.swift`, and `apple/tool/src/build/canonical.rs` builds the archive.

`text/` holds the font (Inter 4.1 with its `ss01` and `ss03` letters, SIL Open Font License), the
shaper that layout measures with and the rasterizer. The engine publishes glyph lines only when it
is built with `--cfg exact_tier2_text`, and pictures with `--cfg exact_typography --cfg
exact_canvas_images`, vectors with `--cfg exact_vectors`, and opacities and gradients with `--cfg
exact_native`, so every build that uses this renderer sets all five.

## Checks

`cargo test -p exact-canonical --lib` and `cargo test -p exact-canonical-text` need no GPU. The pixel
tests draw on one, and need `export RUSTFLAGS='--cfg exact_tier2_text --cfg exact_typography --cfg
exact_canvas_images --cfg exact_vectors --cfg exact_native --cfg exact_host_appkit'`. The last is there
because the engine refuses a page with a gradient unless its host draws one.

On a Mac with Xcode:

```sh
cargo test --manifest-path canonical/checks/Cargo.toml --test pixels -- --ignored
```

On Linux, with the pinned software driver and shader validator:

```sh
eval "$(bun gpu/scripts/vulkan-environment.mjs)"
export EXACT_VULKAN_MANIFEST_SHA256=$(cat canonical/checks/tests/vulkan.sha256)
cargo test --manifest-path canonical/checks/Cargo.toml --test pixels -- --ignored
```

To use a machine's own GPU, set `VK_DRIVER_FILES` to its driver's file after the first line.

After a change to `canonical.wgsl`, the Linux tests name the new digest for
`checks/tests/vulkan.sha256`. If the picture was meant to change, draw the stored ones again with the
software driver: run `EXACT_CANONICAL_WRITE=1` with the filter `every_device`, and look at the
difference before you commit it.

`checks/page/` draws pages of apps to pictures, and names what this renderer refuses of each. Name a
folder and the pages, each an app and a path in it:

```sh
EXACT_PAGES=/tmp/pages cargo run --manifest-path canonical/checks/Cargo.toml --example page -- shop shop/product/hearthline
```

On a Mac, `cargo test -p exact-macos --test appkit_hardware -- --ignored the_canonical_renderer`
builds a small app that chooses this renderer, and looks at the pixels of its window.

`checks/scroll/` holds two programs that scroll one list in a Mac window, drawn by this renderer and
by AppKit, to compare what each costs.

`text/tests/widths.tsv` holds a browser's widths. To measure them again, open `text/tests/widths.html`
in Chrome with `--allow-file-access-from-files --font-render-hinting=none
--force-device-scale-factor=4`, and copy the rows it writes.
