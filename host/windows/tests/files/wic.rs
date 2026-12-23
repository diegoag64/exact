use super::{super::PicturePreview, *};
use exact_plan::Value;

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

fn available(bytes: &[u8]) -> windows::core::Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        let result = pixel(bytes);
        CoUninitialize();
        result
    }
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
        let available = available(bytes);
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
fn seeded_wic_turns_and_mirrors_a_photo_as_its_file_says() {
    // Stored 128 by 64, red on the left and blue on the right, with an `irot`
    // box. An `imir` box has the same length, so a copy of the file can ask for
    // any turn, counted in quarters anticlockwise, or for either mirror.
    let red = |p: &[u8]| p[0] > 200 && p[2] < 60;
    let blue = |p: &[u8]| p[2] > 200 && p[0] < 60;
    for (format, bytes) in [
        ("HEIC", include_bytes!("halves.heic").as_slice()),
        ("AVIF", include_bytes!("halves.avif").as_slice()),
    ] {
        if let Err(error) = available(bytes) {
            eprintln!("{format} unavailable on this host: {error}");
            continue;
        }
        let at = bytes.windows(4).position(|w| w == b"irot").unwrap();
        let with = |kind: &[u8; 4], value| {
            let mut file = bytes.to_vec();
            file[at..at + 4].copy_from_slice(kind);
            file[at + 4] = value;
            let (raster, w, h) = decode(&file, 32).unwrap();
            let last = raster.rgba.len() - 4;
            let ends = [raster.rgba[..4].to_vec(), raster.rgba[last..].to_vec()];
            ((raster.width, raster.height), (w, h), ends)
        };
        for (kind, value, wide, red_first) in [
            (b"irot", 0, true, true),
            (b"irot", 1, false, false),
            (b"irot", 2, true, false),
            (b"irot", 3, false, true),
            (b"imir", 0, true, true),
            (b"imir", 1, true, false),
        ] {
            let (shown, size, [first, last]) = with(kind, value);
            let case = format!("{format} {} {value}", kind.escape_ascii());
            assert_eq!(size, if wide { (128, 64) } else { (64, 128) }, "{case}");
            assert_eq!(shown, if wide { (32, 16) } else { (16, 32) }, "{case}");
            let [first, last] = if red_first {
                [first, last]
            } else {
                [last, first]
            };
            assert!(red(&first) && blue(&last), "{case} {first:?} {last:?}");
        }
        eprintln!("{format} turned and mirrored");
    }
}

#[test]
fn seeded_wic_frame_limits_before_scaling() {
    let fit = |w, h, limit| target((w, h), limit);
    assert_eq!(fit(8192, 2048, 192), Some((192, 48)));
    assert_eq!(fit(4096, 4096, 1024), Some((1024, 1024)));
    assert_eq!(fit(100, 50, 192), Some((100, 50)));
    for (w, h) in [(0, 1), (1, 0), (8193, 1), (1, 8193), (4096, 4097)] {
        assert_eq!(fit(w, h, 192), None);
    }
}
