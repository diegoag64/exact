use super::*;

#[test]
fn seeded_negative_origin_is_not_a_pixel_offset() {
    let left = Rect {
        left: -2560,
        top: -90,
        right: 0,
        bottom: 1350,
    };
    assert_eq!(left.pixel(-1, 0), Some((2559, 90)));
    assert_eq!(left.pixel(0, 0), None);
}
