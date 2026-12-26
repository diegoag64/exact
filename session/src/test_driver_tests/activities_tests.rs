use super::*;

const APP: &str = r#"type PushStart = { kind: string, generation: string, shape: string }
type Activities = {
  linked: bool,
  frequentPushesEnabled: bool,
  pushToStartToken: string?,
  pushToStartActivities: PushStart[],
}
component App:
  resource activities = exactActivities() as shape Activities
  view:
    column:
      text activities.pushToStartToken ?? "none" testId="token"
      text `${activities.linked} ${activities.frequentPushesEnabled}` testId="facts"
      for start in activities.pushToStartActivities key=start.kind:
        text `${start.kind} ${start.generation} ${start.shape}` testId=start.kind
"#;

/// The host of a test has no activities, so the file gives them (LLP 1126.001 WP9).
#[test]
fn a_test_gives_the_push_start_token_and_the_activities() {
    let out = run_fixture(
        APP,
        r#"test "no host":
  expect text "token" == "none"
  expect text "facts" == "false false"
  expect tree missing "fast"
test "a token that changes":
  answer source "exactActivities" with {"frequentPushesEnabled":true,"pushToStartToken":"a1","pushToStartActivities":[{"kind":"fast","generation":"g","shape":"s"}]}
  expect text "token" == "a1"
  expect text "facts" == "false true"
  expect text "fast" == "fast g s"
  answer source "exactActivities" with {"frequentPushesEnabled":false,"pushToStartToken":"b2","pushToStartActivities":[]}
  expect text "token" == "b2"
  expect tree missing "fast"
  reload
  expect text "token" == "b2"
"#,
    );
    assert_eq!(out.text, "2 tests, 0 failed", "{:?}", out.findings);
}

#[test]
fn an_answer_without_a_declared_field_fails_the_test_by_name() {
    for answer in [r#"{"pushToStartToken":"a1"}"#, "7"] {
        let step = format!("  answer source \"exactActivities\" with {answer}\n");
        let test = format!("test \"part\":\n{step}  expect text \"token\" == \"a1\"\n");
        let out = run_fixture(APP, &test);
        let found = format!("{:?}", out.findings);
        assert!(
            found.contains("needs every field that the app declares"),
            "{found}"
        );
    }
    let quiet = "component App:\n  view:\n    text \"Hi\" testId=\"token\"\n";
    let test = "test \"unread\":\n  answer source \"exactActivities\" with {}\n  expect text \"token\" == \"Hi\"\n";
    let out = run_fixture(quiet, test);
    let found = format!("{:?}", out.findings);
    assert!(found.contains("undeclared app source"), "{found}");
}
