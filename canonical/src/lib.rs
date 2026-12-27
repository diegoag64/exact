//! The canonical renderer (LLP 1172.023.007): the scene's display list as GPU frames that
//! give the same picture on every device.
//!
//! [`lower`] turns a display list into [`Quad`]s in device pixels, on the CPU, so every
//! device is given the same numbers. [`Renderer`] turns quads into `gpu/device` frames.
#![forbid(unsafe_code)]
mod lower;
mod render;

pub use lower::{Corners, Quad, Scheme, Shape, lower};
pub use render::{CANONICAL_WGSL, Renderer, vertex_layout};

#[cfg(test)]
mod tests;
