//! The windows of a signed-in iPad app share its sign-in and its rows (LLP 1172.009.001).
use super::*;

/// The signed-in Notes with buttons that open another window and close their own.
fn windowed(port: u16) -> build::Product {
    product_of(port, OPTIONS, |text| {
        let mut text = text.to_owned();
        for (at, more) in [
            (
                "  action home:\n",
                "  action another:\n    openWindow(path(\"note\", \"other\"))\n  action done:\n    close()\n",
            ),
            (
                "      if !signedIn && !pending(signInAttempt):\n",
                "      button \"Close window\" press=done\n",
            ),
            (
                "        button \"Sign out\" press=signOut testId=\"sign-out\"\n",
                "        button \"Open another\" press=another\n",
            ),
        ] {
            assert_eq!(text.matches(at).count(), 1, "{at}");
            text = text.replacen(at, &format!("{more}{at}"), 1);
        }
        text
    })
}

#[test]
#[ignore = "drives Notebook signed in on an iPad Simulator the test creates"]
fn the_windows_of_a_signed_in_app_share_its_notes_and_its_sign_out() {
    let idp = provider(0, "acct-a");
    let app = windowed(port(&idp));
    let device = simulator::Simulator::pad("account-scenes").unwrap();
    device.install(&app).unwrap();
    let other = "Choose a note from this account to edit it.";
    let place = format!("wait {other}");
    let script = [
        "launch",
        "tap Sign in",
        "sheet required",
        "wait Signed in as acct-a",
        "type New note=alpha-note",
        "tap Add note",
        "wait alpha-note",
        // The second window opens at its own place and has the rows of the first.
        "tap Open another",
        &place,
        "wait alpha-note",
        "see second",
        "type New note=beta-note",
        "tap Add note",
        "wait beta-note",
        "tap Close window",
        "away",
        "activate",
        "wait beta-note",
        "see first",
        // A sign-out in the second window reaches the first while it is in the background.
        "tap Open another",
        &place,
        "tap Sign out",
        "wait Sign in",
        "see out",
        "tap Close window",
        "away",
        "activate",
        "frames back=Sign in",
        "menu Notes",
    ];
    let seen = Driver::build().drive(&device, &app.identifier, &script);
    let shows = |name: &str, label: &str| seen[name].last().unwrap().iter().any(|l| l == label);
    let signed_in = signed_in_as("acct-a");
    assert!(shows("second", &signed_in), "{seen:?}");
    assert!(shows("first", ALPHA) && !shows("first", other), "{seen:?}");
    for frame in seen["out"].iter().chain(&seen["back"]) {
        let kept = [&*signed_in, ALPHA, BETA, other];
        assert!(!frame.iter().any(|l| kept.contains(&&**l)), "{frame:?}");
    }
    assert!(shows("menu", "New Window"), "{seen:?}");
}
