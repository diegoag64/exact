//! System glyphs for the surface thread. A top-down DIB gives the atlas one coverage per pixel.
use exact_gpu_surface::{Bitmap, Font, Glyphs, Metrics, Pixels};
use std::ptr::null_mut;
use windows_sys::Win32::Graphics::Gdi::*;

pub(super) fn glyphs() -> Box<dyn Glyphs> {
    // SAFETY: A private memory DC belongs to the surface's thread.
    let dc = unsafe { CreateCompatibleDC(null_mut()) };
    Box::new(System { dc, selected: None })
}

struct System {
    dc: HDC,
    selected: Option<Face>,
}

struct Face {
    name: String,
    size: i32,
    weight: u16,
    italic: bool,
    handle: HFONT,
}

impl Drop for System {
    fn drop(&mut self) {
        if !self.dc.is_null() {
            // SAFETY: Releasing the private DC deselects the last font before its drop.
            unsafe { DeleteDC(self.dc) };
        }
    }
}

impl Drop for Face {
    fn drop(&mut self) {
        // SAFETY: Only a deselected font is dropped.
        unsafe { DeleteObject(self.handle) };
    }
}

fn family(name: &str) -> &str {
    match name {
        "ui-monospace" | "monospace" => "Consolas",
        "serif" | "ui-serif" => "Georgia",
        "system-ui" | "sans-serif" | "ui-sans-serif" | "ui-rounded" => "Segoe UI",
        name => name,
    }
}

impl System {
    fn select(&mut self, font: &Font<'_>) -> Option<TEXTMETRICW> {
        if self.dc.is_null() {
            return None;
        }
        let name = family(font.family);
        let size = font.size.round().clamp(1., 1024.) as i32;
        let same = self.selected.as_ref().is_some_and(|face| {
            face.name == name
                && face.size == size
                && face.weight == font.weight
                && face.italic == font.italic
        });
        // SAFETY: The name is terminated. The private DC keeps the font selected until
        // the next successful selection or the surface's drop.
        unsafe {
            if !same {
                let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
                let handle = CreateFontW(
                    -size,
                    0,
                    0,
                    0,
                    font.weight.into(),
                    font.italic.into(),
                    0,
                    0,
                    DEFAULT_CHARSET.into(),
                    0,
                    0,
                    ANTIALIASED_QUALITY.into(),
                    0,
                    wide.as_ptr(),
                );
                if handle.is_null() {
                    return None;
                }
                let next = Face {
                    name: name.into(),
                    size,
                    weight: font.weight,
                    italic: font.italic,
                    handle,
                };
                if SelectObject(self.dc, handle).is_null() {
                    return None;
                }
                self.selected = Some(next);
            }
            let mut metrics = TEXTMETRICW::default();
            (GetTextMetricsW(self.dc, &mut metrics) != 0).then_some(metrics)
        }
    }

    fn width(&self, text: &[u16]) -> Option<i32> {
        let mut size = Default::default();
        // SAFETY: The slice lives through the call, which writes one SIZE.
        let ok = unsafe {
            GetTextExtentPoint32W(
                self.dc,
                text.as_ptr(),
                text.len().try_into().ok()?,
                &mut size,
            )
        };
        (ok != 0).then_some(size.cx)
    }
}

impl Glyphs for System {
    fn metrics(&mut self, font: &Font<'_>) -> Metrics {
        let measured = self.select(font).and_then(|metrics| {
            Some(Metrics {
                advance: self.width(&[48])? as f32,
                ascent: metrics.tmAscent as f32,
                descent: metrics.tmDescent as f32,
            })
        });
        measured.unwrap_or_else(|| exact_gpu_surface::Boxes.metrics(font))
    }

    fn rasterize(&mut self, cluster: &str, font: &Font<'_>) -> Option<Bitmap> {
        if cluster.trim().is_empty() {
            return Some(Bitmap {
                size: [0, 0],
                left: 0,
                top: 0,
                pixels: Pixels::Alpha(Vec::new()),
            });
        }
        let metrics = self.select(font)?;
        let text: Vec<_> = cluster.encode_utf16().collect();
        let h = metrics.tmHeight;
        let pad = h / 2;
        let w = self.width(&text)?.checked_add(2 * pad)?;
        if !(1..=4096).contains(&w) || !(1..=4096).contains(&h) {
            return None;
        }
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bits = null_mut();
        let dc = self.dc;
        // SAFETY: The 32-bit rows have no padding. Flush before reading and release the
        // bitmap only after copying the coverage and restoring the previous selection.
        let pixels = unsafe {
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                return None;
            }
            bits.cast::<u32>().write_bytes(0, (w * h) as usize);
            let old = SelectObject(dc, bitmap);
            if old.is_null() {
                DeleteObject(bitmap);
                return None;
            }
            SetTextColor(dc, 0xffffff);
            SetBkColor(dc, 0);
            let drawn = TextOutW(dc, pad, 0, text.as_ptr(), text.len() as i32);
            let flushed = GdiFlush();
            let pixels = (drawn != 0 && flushed != 0).then(|| {
                let rows = std::slice::from_raw_parts(bits.cast::<u32>(), (w * h) as usize);
                rows.iter().map(|&p| p as u8).collect()
            });
            SelectObject(dc, old);
            DeleteObject(bitmap);
            pixels
        }?;
        Some(Bitmap {
            size: [w as u32, h as u32],
            left: -pad,
            top: metrics.tmAscent,
            pixels: Pixels::Alpha(pixels),
        })
    }
}

#[test]
fn a_missing_context_leaves_the_glyph_blank() {
    let mut glyphs = System {
        dc: null_mut(),
        selected: None,
    };
    for name in ["serif", "ui-serif"] {
        assert_eq!(family(name), "Georgia");
        let font = Font {
            family: name,
            weight: 400,
            italic: false,
            size: 16.,
        };
        assert!(glyphs.metrics(&font).advance > 0.);
        assert!(glyphs.rasterize("A", &font).is_none());
    }
}
