use super::*;

fn dispatch_reusing(
    host: &mut exact_windows::Host,
    input: exact_windows::Input,
    spare: &mut Vec<u32>,
    mut show: impl FnMut(Frame) -> Result<Frame, String>,
) -> Result<bool, String> {
    exact_windows::dispatch_layers(host, input, spare, None, |frame, quads| {
        show(frame).map(|frame| (frame, quads))
    })
}

#[test]
fn seeded_dirty_spare_and_failed_resize_preserve_the_displayed_frame() {
    let mut host = boot().host;
    let mut spare = vec![0x1234_5678; 320 * 240];
    let initial = spare.as_ptr();
    dispatch_reusing(&mut host, Expose, &mut spare, Ok).unwrap();
    let first = host.presented().unwrap();
    assert_eq!(first.frame.pixels.as_ptr(), initial);
    assert_eq!(first.frame, host.stage().frame);
    assert!(spare.is_empty());

    dispatch_reusing(&mut host, Size(384, 258), &mut spare, Ok).unwrap();
    assert_eq!(spare.as_ptr(), initial);
    spare.fill(0x1234_5678);
    dispatch_reusing(&mut host, Size(279, 233), &mut spare, Ok).unwrap();
    let shown = host.presented().unwrap().clone();
    assert_eq!(host.presented().unwrap().frame.pixels.as_ptr(), initial);
    assert_eq!(shown.frame, host.stage().frame);
    assert_eq!(shown.controls, host.stage().controls);
    let failed = dispatch_reusing(&mut host, Size(501, 320), &mut spare, |_| {
        Err("lost surface".into())
    });
    assert_eq!(failed.unwrap_err(), "lost surface");
    assert!(host.stale());
    assert_eq!(host.presented().unwrap().frame, shown.frame);
    assert_eq!(host.presented().unwrap().controls, shown.controls);
    dispatch_reusing(&mut host, Tick, &mut spare, Ok).unwrap();
    assert_eq!(host.presented().unwrap().frame, host.stage().frame);
}

#[test]
fn seeded_large_spare_is_released_when_the_window_shrinks() {
    let mut host = boot().host;
    let mut spare = Vec::new();
    dispatch_reusing(&mut host, Size(2048, 1025), &mut spare, Ok).unwrap();
    dispatch_reusing(&mut host, Size(320, 240), &mut spare, Ok).unwrap();
    assert_eq!(spare.capacity(), 0);
}
