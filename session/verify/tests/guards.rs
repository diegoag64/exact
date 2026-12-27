//! What the `urls` claim says about pages behind a sign-in guard.

use exact_session_verify::{verify, Options};
use exact_session_verify_api::{Fact, Outcome};

const APP: &str = r#"routes nav:
  tab diary "/"
    when signedIn else redirect login
  tab shop "/shop"
    when signedIn else redirect login
    product "/products/:id"
  login "/login" ?next: string = "/"
    when !signedIn else redirect diary
  notfound
component App:
  state token = "" persist
  state loaded = false
  derive signedIn = token != ""
  derive next = searchParam(top(nav), "next")
  action enter:
    token = "a"
    loaded = true
    nav = reset(nav, next == "" ? "/" : next)
  action show:
    nav = open(nav, "/products/7")
  view:
    column navigationKey=`${top(nav).id}`:
      if signedIn:
        text top(nav).name
        if top(nav).name == "diary":
          button "Show" press=show testId="show"
      else:
        button "Enter" press=enter testId="enter"
"#;

/// The verdict of `urls`, and all that the claim says.
fn urls(source: &str) -> (&'static str, String) {
    let app = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(app.path().join(name), text).unwrap();
    write("app.json", r#"{"app":{"id":"test.guards","name":"Guards"}}"#);
    write("app.contract", source);
    let options = Options { depth: 2, ..Options::default() };
    let receipt = verify(app.path(), &options, exact_session::built_carrier(), None).unwrap();
    let claim = receipt.claim(Fact::Urls);
    let verdict = match claim.outcome() {
        Outcome::Held { .. } => "held",
        Outcome::False { .. } => "false",
        Outcome::Unknown { .. } => "unknown",
        Outcome::NotProven { .. } => "not proven",
    };
    (verdict, claim.to_string())
}

fn changed(from: &str, to: &str) -> String {
    assert_eq!(APP.matches(from).count(), 1, "{from}");
    APP.replace(from, to)
}

#[test]
fn a_kept_sign_in_opens_the_pages_behind_it_again() {
    let (verdict, claim) = urls(APP);
    assert_eq!(verdict, "held", "{claim}");
    assert!(!claim.contains("Not shown to reopen"), "{claim}");
}

#[test]
fn a_declared_redirect_is_no_broken_address_and_is_named() {
    let (verdict, claim) = urls(&changed(" persist", ""));
    assert_eq!(verdict, "held", "{claim}");
    // An address that no route matches opens above the guarded page of its tab.
    assert!(claim.contains("lets a guard admit them: /, /no-declared-route/"), "{claim}");
    assert!(claim.contains(", /products/7"), "{claim}");
}

#[test]
fn a_page_behind_a_guard_that_reopens_elsewhere_is_false() {
    let source = changed("nav = open(nav, \"/products/7\")", "nav = push(nav, \"/products/7\")");
    let (verdict, claim) = urls(&source);
    assert_eq!(verdict, "false", "{claim}");
    let tabs = "from \"/products/7\" \"diary\"";
    assert!(claim.contains(tabs) && claim.contains("to \"/products/7\" \"shop\""), "{claim}");
}

#[test]
fn a_page_that_a_relaunch_leaves_blank_is_not_held() {
    let shown = "        text top(nav).name\n        if top(nav).name == \"diary\":";
    let source = changed(shown, "        if loaded && top(nav).name == \"diary\":");
    let (verdict, claim) = urls(&source);
    assert_eq!(verdict, "unknown", "{claim}");
    assert!(claim.contains("at /: a cold open draws nothing"), "{claim}");
}
