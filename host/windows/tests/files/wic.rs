use super::*;
use windows::Win32::{Graphics::Imaging::*, System::Com::*};

// Probe the installed codec independently, without the preview's format
// selection or scaler. Some installations can read headers but not pixels.
unsafe fn pixel(bytes: &[u8]) -> windows::core::Result<()> {
    let factory: IWICImagingFactory =
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let stream = factory.CreateStream()?;
    stream.InitializeFromMemory(bytes)?;
    let decoder = factory.CreateDecoderFromStream(
        &stream,
        std::ptr::null(),
        WICDecodeMetadataCacheOnDemand,
    )?;
    let frame = decoder.GetFrame(0)?;
    let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &frame)?;
    let rect = WICRect {
        X: 0,
        Y: 0,
        Width: 1,
        Height: 1,
    };
    source.CopyPixels(&rect, 4, &mut [0; 4])
}

#[test]
fn seeded_wic_samples_local_photos_before_publication() {
    let local = PicturePreview::local_files();
    // Solid red, encoded from a 1152 by 576 color source.
    let mut heix = *include_bytes!("red.heic");
    heix[8..12].copy_from_slice(b"heix");
    let mut mif1 = heix;
    mif1[8..12].copy_from_slice(b"mif1");
    for (format, bytes) in [
        ("HEIX", heix.as_slice()),
        ("MIF1", mif1.as_slice()),
        ("HEIC", include_bytes!("red.heic").as_slice()),
        ("AVIF", include_bytes!("red.avif").as_slice()),
    ] {
        let available = unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let result = pixel(bytes);
            CoUninitialize();
            result
        };
        assert!(PicturePreview::default().publish(bytes).is_err());
        assert!(local.publish(&bytes[..32]).is_err());
        local.begin_thumbnails(1);
        let Value::List(keys) = local
            .thumbnails(1, &["bad".into(), "photo".into()], |id| {
                Ok(if id == "bad" {
                    bytes[..32].to_vec()
                } else {
                    bytes.to_vec()
                })
            })
            .unwrap()
        else {
            panic!("expected thumbnail keys")
        };
        assert_eq!(keys[0].as_str(), Some(""));
        let thumbnail = keys[1].as_str().unwrap();
        if let Err(error) = available {
            eprintln!("{format} unavailable on this host: {error}");
            assert!(thumbnail.is_empty());
            assert!(local.publish(bytes).unwrap_err().contains("Windows"));
            continue;
        }
        let (key, w, h) = local.publish(bytes).unwrap();
        assert_eq!((w, h), (1152, 576));
        for (source, width) in [(thumbnail, 192), (key.as_str(), 1024)] {
            let picture = local.take(source).unwrap();
            assert_eq!((picture.width, picture.height), (width, width / 2));
            let [red, green, blue, alpha] = picture.pixels[0].to_be_bytes();
            assert!(red > 240 && green < 15 && blue < 15 && alpha == 255);
            eprintln!(
                "{format} decoded at {} by {}",
                picture.width, picture.height
            );
        }
    }
}

#[test]
fn seeded_wic_frame_limits_before_scaling() {
    assert_eq!(fit(8192, 2048, 192), Some((192, 48)));
    assert_eq!(fit(4096, 4096, 1024), Some((1024, 1024)));
    for (w, h) in [(0, 1), (1, 0), (8193, 1), (1, 8193), (4096, 4097)] {
        assert_eq!(fit(w, h, 192), None);
    }
}
