use super::app;

#[test]
fn packaged_catalogue_starts_offline() {
    use exact_windows::{Display, Input};
    let (plan, endpoint) = app().unwrap();
    let mut window = Display::with_calls(plan, endpoint, (640, 480), 96, || {}).unwrap();
    window.dispatch(Input::Expose, |f, _| Ok(f)).unwrap();
    assert!(window.host.find("offline").is_some());
    assert!(window.host.find("connect").is_some());
}
