//! ActivityKit gives a push-to-start token (LLP 1126.001 WP9).
use super::*;

const SOURCE: &str = r#"type PushStart = { kind: string, generation: string, shape: string }
type Activities = { linked: bool, pushToStartToken: string?, pushToStartActivities: PushStart[] }
component App:
  resource activities = exactActivities() as shape Activities
  derive first = match first(activities.pushToStartActivities) { case some(a) => a.kind, case none => "nothing" }
  view:
    text `${activities.pushToStartToken ?? "none"} ${first} ${activities.linked}`
"#;

fn send(session: &mut Session, token: &str) -> i32 {
    let json = format!(
        r#"{{"activities":[],"frequentPushesEnabled":true,"pushToStartActivities":[{{"kind":"fast","generation":"g","shape":"s"}}],"pushToStartToken":{token}}}"#
    );
    let raw = (session as *mut Session).cast();
    unsafe { crate::activities::exact_session_activities(raw, json.as_ptr(), json.len()) }
}

fn text(session: &mut Session) -> String {
    let shown = presented(session);
    String::from_utf8(shown.utf8.clone()).unwrap()
}

#[test]
fn a_new_push_start_token_reaches_an_open_app_and_one_from_before_its_first_frame() {
    let plan = contract::compile(SOURCE).unwrap().encode();
    let boot = || Session::boot::<false>(&plan, 1, 390., 700., 17., Box::new(Measured)).unwrap();
    let mut silent = boot();
    silent.engine().unwrap().open("/").unwrap();
    assert_eq!(text(&mut silent), "none nothing false");

    let mut session = boot();
    assert_eq!(send(&mut session, "null"), 0, "nothing to take yet");
    session.engine().unwrap().open("/").unwrap();
    assert_eq!(text(&mut session), "none fast false");
    for (token, shown) in [(r#""a1""#, "a1 fast false"), (r#""b2""#, "b2 fast false")] {
        assert_eq!(send(&mut session, token), 1);
        assert_eq!(text(&mut session), shown);
        assert_eq!(send(&mut session, token), 0, "nothing changed");
    }
}
