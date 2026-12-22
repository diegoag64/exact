use display::Picture;
use exact_linux_api::Raster;
use exact_plan::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Pending {
    preview: Option<(String, Picture)>,
    owner: Option<u64>,
    thumbnails: HashMap<String, Picture>,
}

/// A window's serial worker publishes one preview and a separate group of
/// thumbnails. Only a resource reply can mount their keys in the painter.
#[derive(Clone, Default)]
pub struct PicturePreview {
    pending: Arc<Mutex<Pending>>,
    #[cfg(feature = "local-photos")]
    granted_file: bool,
}

impl PicturePreview {
    /// Allow local photo codecs only for files read through a grant.
    #[cfg(feature = "local-photos")]
    pub fn local_files() -> Self {
        Self {
            granted_file: true,
            ..Self::default()
        }
    }

    /// The Contract record shared by file and embedded image resources.
    pub fn record(&self, bytes: &[u8]) -> Result<Value, String> {
        let (key, width, height) = self.publish(bytes)?;
        Ok(Value::record(vec![
            key.into(),
            Value::Number(width as f64),
            Value::Number(height as f64),
        ]))
    }

    #[cfg(feature = "embedded-pictures")]
    pub fn embedded(&self, encoded: &str) -> Result<Value, String> {
        use base64::{engine::general_purpose::STANDARD, Engine};
        if encoded.len() > 1 << 20 {
            return Err("Encoded image exceeds 1 MiB".into());
        }
        let bytes = STANDARD
            .decode(encoded)
            .map_err(|_| "Invalid base64 image")?;
        Self {
            pending: self.pending.clone(),
            #[cfg(feature = "local-photos")]
            granted_file: false,
        }
        .record(&bytes)
    }

    /// Decode authorized bytes on a serial worker. Return the opaque image
    /// source and the oriented dimensions before scaling.
    pub fn publish(&self, bytes: &[u8]) -> Result<(String, u32, u32), String> {
        let (picture, width, height) = self.decode(bytes, 1024)?;
        let key = Self::key()?;
        self.pending.lock().unwrap().preview = Some((key.clone(), picture));
        Ok((key, width, height))
    }

    fn key() -> Result<String, String> {
        let id = getrandom::u64().map_err(|e| e.to_string())?;
        Ok(format!("{id:016x}"))
    }

    fn decode(&self, bytes: &[u8], limit: u16) -> Result<(Picture, u32, u32), String> {
        let (raster, width, height) = match exact_linux_api::raster(bytes) {
            Ok(r @ Raster { width, height, .. }) => (r, width, height),
            #[cfg(feature = "local-photos")]
            Err(error) if self.granted_file => match bytes.get(4..12) {
                #[cfg(windows)]
                Some(b"ftypheic" | b"ftypheix" | b"ftypmif1" | b"ftypavif")
                    if bytes.len() <= 8 << 20 && !bytes.starts_with(&[0xff, 0xd8]) =>
                {
                    wic(bytes, limit).map_err(|e| format!("Windows HEIF decoding failed: {e}"))?
                }
                _ => Raster::reduced_jpeg(bytes, limit).ok_or(error)?,
            },
            Err(error) => return Err(error),
        };
        let (w, h) = (raster.width, raster.height);
        let mut image = image::RgbaImage::from_raw(w, h, raster.rgba).ok_or("Invalid raster")?;
        if w.max(h) > u32::from(limit) {
            let (w, h) = fit(w, h, limit).ok_or("Invalid raster dimensions")?;
            image = image::imageops::thumbnail(&image, w, h);
        }
        let picture = Picture {
            width: image.width(),
            height: image.height(),
            pixels: image.pixels().map(|p| u32::from_be_bytes(p.0)).collect(),
        };
        Ok((picture, width, height))
    }

    /// Replace the window's pending thumbnails before queueing a call.
    pub fn begin_thumbnails(&self, key: u64) {
        let mut pending = self.pending.lock().unwrap();
        pending.owner = Some(key);
        pending.thumbnails.clear();
    }

    /// Pass the retired call key, or None when closing the window.
    pub fn cancel_thumbnails(&self, key: Option<u64>) {
        let mut pending = self.pending.lock().unwrap();
        if key.is_none() || key == pending.owner {
            pending.owner = None;
            pending.thumbnails.clear();
        }
    }

    /// Read authorized bytes on the serial worker. A failed picture keeps
    /// its position as an empty source. Cancellation stops the next read.
    pub fn thumbnails(
        &self,
        key: u64,
        ids: &[String],
        mut read: impl FnMut(&str) -> Result<Vec<u8>, String>,
    ) -> Result<Value, String> {
        if !(1..=4).contains(&ids.len())
            || ids.iter().enumerate().any(|(i, id)| ids[..i].contains(id))
        {
            return Err("Choose one to four distinct pictures.".into());
        }
        let current = || {
            let pending = self.pending.lock().unwrap();
            (pending.owner == Some(key))
                .then_some(pending)
                .ok_or("Retired thumbnails")
        };
        let mut sources = Vec::new();
        let mut pictures = HashMap::new();
        for id in ids {
            drop(current()?);
            if let Ok((picture, ..)) = read(id).and_then(|bytes| self.decode(&bytes, 192)) {
                let source = Self::key()?;
                pictures.insert(source.clone(), picture);
                sources.push(source.into());
            } else {
                sources.push("".into());
            }
        }
        current()?.thumbnails = pictures;
        Ok(Value::list(sources))
    }

    pub(crate) fn take(&self, source: &str) -> Option<Picture> {
        let mut pending = self.pending.lock().unwrap();
        if let Some((_, picture)) = pending.preview.take_if(|(key, _)| key == source) {
            return Some(picture);
        }
        pending.thumbnails.remove(source)
    }
}

#[cfg(all(test, windows, feature = "local-photos"))]
#[path = "../tests/files/wic.rs"]
mod tests;

fn fit(w: u32, h: u32, limit: u16) -> Option<(u32, u32)> {
    if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) || w * h > 1 << 24 {
        return None;
    }
    let edge = w.max(h);
    let target = edge.min(u32::from(limit));
    let scale = |n: u32| ((n * target + edge / 2) / edge).max(1);
    Some((scale(w), scale(h)))
}

#[cfg(all(windows, feature = "local-photos"))]
fn wic(bytes: &[u8], limit: u16) -> windows::core::Result<(Raster, u32, u32)> {
    use windows::Win32::{Foundation::E_INVALIDARG, Graphics::Imaging::*, System::Com::*};
    // The stream borrows the authorized bytes until the scaler has copied the pixels.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let result = (|| {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let stream = factory.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = factory.CreateDecoder(&GUID_ContainerFormatHeif, std::ptr::null())?;
            decoder.Initialize(&stream, WICDecodeMetadataCacheOnDemand)?;
            let frame = decoder.GetFrame(0)?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h)?;
            let (width, height) = fit(w, h, limit).ok_or(E_INVALIDARG)?;
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&frame, width, height, WICBitmapInterpolationModeFant)?;
            let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &scaler)?;
            let mut rgba = vec![0; (width * height * 4) as usize];
            source.CopyPixels(std::ptr::null(), width * 4, &mut rgba)?;
            let raster = Raster {
                width,
                height,
                rgba,
            };
            Ok((raster, w, h))
        })();
        CoUninitialize();
        result
    }
}
