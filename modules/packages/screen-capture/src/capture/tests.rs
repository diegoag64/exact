use super::*;
use exact_grants::policy::AppGrantPolicy;

#[test]
fn seeded_missing_grant_never_prompts_and_decline_never_authorizes() {
    let grants = |op: &str| {
        AppGrantPolicy::parse_json(&format!(
        r#"{{"version":1,"app":[{{"cap":"native.module","module":"screen-capture","ops":["{op}"]}}],"packages":{{}}}}"#
    )).unwrap().app
    };
    assert!(Consent::authorize(&grants("record"), || panic!("unexpected prompt")).is_err());
    let allowed = grants("captureScreens");
    assert!(Consent::authorize(&allowed, || false).is_err());
    let consent = Consent::authorize(&allowed, || true).unwrap();
    let revoked = consent.start(&grants("record"), || panic!("unexpected capture"));
    assert_eq!(revoked.err().unwrap().code(), E_ACCESSDENIED);
}

#[test]
fn seeded_mixed_dpi_starts_every_display_before_readback() {
    let displays = [
        Monitor {
            handle: HMONITOR::default(),
            bounds: Rect {
                left: -6,
                top: -1,
                right: 0,
                bottom: 2,
            },
            dpi: 144,
        },
        Monitor {
            handle: HMONITOR::default(),
            bounds: Rect {
                left: 0,
                top: 0,
                right: 4,
                bottom: 2,
            },
            dpi: 96,
        },
    ];
    let primary = &displays[1..];
    assert!(validate_layout(&displays, &displays, (-1, 0)).is_ok());
    assert!(validate_layout(&displays, primary, (1, 0)).is_err());
    assert!(validate_layout(primary, primary, (-1, 0)).is_err());
    // The same display after a scale change, then after a move.
    let now = |top, dpi| Monitor {
        handle: HMONITOR::default(),
        bounds: Rect {
            left: 0,
            top,
            right: 4,
            bottom: top + 2,
        },
        dpi,
    };
    assert!(validate_layout(primary, &[now(0, 96)], (1, 0)).is_ok());
    assert!(validate_layout(primary, &[now(0, 120)], (1, 0)).is_err());
    assert!(validate_layout(primary, &[now(-1, 96)], (1, 0)).is_err());
    let started = std::cell::Cell::new(0);
    let start = |m: &Monitor| {
        started.set(started.get() + 1);
        Ok(m.dpi)
    };
    let ended = freeze(&displays, &|| started.get() == 0, start, |_| {
        panic!("unexpected readback")
    });
    assert_eq!(ended.err().unwrap().code(), E_ABORT);
    assert_eq!(started.replace(0), 1);
    let stills = freeze(&displays, &|| true, start, |dpi| {
        assert_eq!(started.get(), 2);
        Ok(vec![dpi as u8; if dpi == 144 { 72 } else { 32 }])
    })
    .unwrap();
    assert_eq!(stills.len(), 2);
    assert_eq!(stills[0].desktop_edge(2.0, 2.0), Some((-3, 2)));
    assert_eq!(stills[1].desktop_edge(2.0, 2.0), Some((2, 2)));
    assert_eq!(stills[0].bgra[0], 144);
    assert_eq!(stills[1].bgra[0], 96);
    assert_eq!(stills[1].bounds.crop(stills[0].bounds), None);
    assert!(freeze(
        &displays,
        &|| true,
        |m| Ok(m.dpi),
        |dpi| {
            if dpi == 96 {
                Err(Error::from(E_FAIL))
            } else {
                Ok(vec![0; 72])
            }
        }
    )
    .is_err());
}

#[test]
fn seeded_a_silent_display_fails_instead_of_waiting() {
    let (_connected, silent) = std::sync::mpsc::sync_channel::<Result<()>>(1);
    assert!(frame::first(&silent, std::time::Duration::from_millis(1)).is_err());
}

#[test]
#[ignore = "requires an interactive Windows compositor and hardware D3D11"]
fn owned_window_still() -> Result<()> {
    use windows::Win32::Foundation::COLORREF;
    use windows::Win32::Graphics::Gdi::{
        CreateSolidBrush, DeleteObject, FillRect, GetDC, ReleaseDC, UpdateWindow,
    };

    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
        let result = (|| -> Result<_> {
            let window = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!(""),
                WS_POPUP | WS_VISIBLE,
                0,
                0,
                128,
                96,
                None,
                None,
                None,
                None,
            )?;
            let pixels = (|| -> Result<_> {
                UpdateWindow(window).ok()?;
                let dc = GetDC(Some(window));
                let brush = CreateSolidBrush(COLORREF(0x312217));
                let rect = RECT {
                    left: 0,
                    top: 0,
                    right: 128,
                    bottom: 96,
                };
                let painted = FillRect(dc, &rect, brush);
                ReleaseDC(Some(window), dc);
                DeleteObject(brush.into()).ok()?;
                assert_ne!(painted, 0);
                let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
                let item: GraphicsCaptureItem = interop.CreateForWindow(window)?;
                let size = item.Size()?;
                let bounds = Rect {
                    left: 0,
                    top: 0,
                    right: size.Width,
                    bottom: size.Height,
                };
                let bytes = frame::Pending::start(&frame::device()?, item, bounds)?.read()?;
                Ok((bytes, size))
            })();
            DestroyWindow(window)?;
            pixels
        })();
        RoUninitialize();
        let (bytes, size) = result?;
        assert_eq!(bytes.len(), (size.Width * size.Height * 4) as usize);
        let offset = ((size.Height / 2 * size.Width + size.Width / 2) * 4) as usize;
        assert_eq!(&bytes[offset..offset + 4], &[0x31, 0x22, 0x17, 255]);
    }
    Ok(())
}
