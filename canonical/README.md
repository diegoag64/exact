# canonical

Draws the scene's display list with `gpu/device`, giving the same pixels on every device. An app
chooses it; the platform's own drawing is the default (LLP 1172.023.007).

`lower` turns the list into quads in device pixels. `Renderer` turns quads into frames. The host
owns the device and submits them. It draws boxes, solid borders and rectangular clips, and refuses
a page with anything else.

## Checks

`cargo test -p exact-canonical --lib` needs no GPU. The pixel tests draw on one.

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
