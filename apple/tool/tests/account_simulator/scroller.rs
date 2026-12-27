//! A signed-in app reads its safe area and its scrollers through the account's own view.
use super::*;

/// The signed-in Notes with the geometry guide's example above it, over forty rows and over one.
fn measured(port: u16) -> build::Product {
    product_of(port, OPTIONS, |text| {
        let below = |id: &str| {
            format!(
                "(match scrollMetrics(\"{id}\") {{ case some(m) => `${{m.scrollTop + m.clientHeight < m.scrollHeight}}`, case none => \"none\" }})"
            )
        };
        let look = format!(
            "  action look:\n    long = {}\n    short = {}\n",
            below("feed"),
            below("one")
        );
        let mut text = text.to_owned();
        for (at, more) in [
            ("type Clock = {", "type Screen = { safeAreaTop: number }\n"),
            (
                "  state draftText",
                "  state long = \"unread\"\n  state short = \"unread\"\n",
            ),
            (
                "  resource wall",
                "  resource screen = exactViewport() as shape Screen\n",
            ),
            ("  action home:\n", &look),
            (
                "      if !signedIn && !pending(signInAttempt):\n",
                r#"      text `Long ${long}`
      text `Short ${short}`
      text `Top ${screen.safeAreaTop}`
      button "Look" press=look
      scroll id="feed" height=300:
        for i in range(40) key=i:
          text `Row ${i}`
      scroll id="one" height=60:
        text "One row"
"#,
            ),
        ] {
            assert_eq!(text.matches(at).count(), 1, "{at}");
            text = text.replacen(at, &format!("{more}{at}"), 1);
        }
        text
    })
}

#[test]
#[ignore = "drives Notebook signed in on a Simulator the test creates"]
fn a_scroller_answers_in_a_signed_in_app() {
    let idp = provider(0, "acct-a");
    let app = measured(port(&idp));
    let device = simulator::Simulator::fresh_named("account-scroller").unwrap();
    device.install(&app).unwrap();
    Driver::build().drive(
        &device,
        &app.identifier,
        &[
            "launch",
            // The host lays the page out inside the safe area.
            "wait Top 0",
            "tap Look",
            "wait Long true",
            "wait Short false",
            "tap Sign in",
            "sheet required",
            "wait Signed in as acct-a",
            // Signing in shows a new view, whose state starts over.
            "tap Look",
            "wait Long true",
            "wait Short false",
        ],
    );
}
