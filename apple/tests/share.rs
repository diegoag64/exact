//! Exercise the share inbox from the shared item to the route that the app opens.
#![cfg(target_os = "macos")]
mod screen;

/// The inbox and its delivery, with a private directory in place of the App Group.
fn inbox_and_delivery() -> [String; 2] {
    let inbox = include_str!("../share/Inbox.swift")
        .replace(
            "FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)",
            "URL(string: group)",
        )
        .replace(", .completeFileProtection", "");
    let receive =
        include_str!("../share/Receive.swift").replace("import UIKit", "import Foundation");
    [inbox, receive]
}

#[test]
fn a_share_waits_for_mount_and_stays_until_the_route_opens() {
    let [inbox, receive] = inbox_and_delivery();
    let result = screen::compile_and_run(
        "share",
        &[
            ("Inbox.swift", &inbox),
            ("Receive.swift", &receive),
            ("Deadline.swift", include_str!("../share/Deadline.swift")),
            ("Share.swift", include_str!("swift/Share.swift")),
        ],
        &["-parse-as-library"],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn page_stubs() -> String {
    let (stubs, _) = include_str!("swift/Share.swift")
        .split_once("@main")
        .unwrap();
    stubs.replace(r#""/share?text=""#, r#""/inbox""#)
}

#[test]
fn a_shared_link_reaches_the_route_with_its_title() {
    let [inbox, receive] = inbox_and_delivery();
    let stubs = page_stubs();
    let script = include_str!("../share/Page.js");
    let stubs = format!("{stubs}\nlet script = {script:?}\n");
    let result = screen::compile_and_run(
        "share-page",
        &[
            ("Inbox.swift", &inbox),
            ("Receive.swift", &receive),
            ("Query.swift", include_str!("../share/Query.swift")),
            ("Page.swift", include_str!("../share/Page.swift")),
            ("Stubs.swift", &stubs),
            ("SharePage.swift", include_str!("swift/SharePage.swift")),
        ],
        &["-parse-as-library"],
    );
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert!(result.status.success(), "{stderr}");
    let opened = String::from_utf8(result.stdout).unwrap();
    let read = |url: &str| {
        ["link", "name", "body"].map(|name| exact_location::search_param_url(url, name))
    };
    let opened: Vec<_> = opened.lines().map(read).collect();
    let address = "https://example.org/a+b?x=1&y=%26z#part-2";
    assert_eq!(
        opened,
        [
            ["", "", "an older share"],
            [address, "One + two & three", ""],
            [address, "", "Read this"],
            ["", "", "Only text"],
        ]
    );
}

#[test]
fn a_share_survives_relaunch_until_its_own_save_is_acknowledged() {
    let [inbox, receive] = inbox_and_delivery();
    let sdk = include_str!("../../modules/apple-runtime/ExactShare.swift")
        .replace("import ExactModules", "");
    let result = screen::compile_and_run(
        "share-claim",
        &[
            ("Inbox.swift", &inbox),
            ("Receive.swift", &receive),
            ("Query.swift", include_str!("../share/Query.swift")),
            ("Claim.swift", include_str!("../share/Claim.swift")),
            ("Stubs.swift", &page_stubs()),
            ("ExactShare.swift", &sdk),
            ("ShareClaim.swift", include_str!("swift/ShareClaim.swift")),
        ],
        &["-parse-as-library"],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

/// The request of a share handler carries a kept secret only to a declared origin.
#[test]
fn a_shared_secret_goes_only_to_a_declared_origin() {
    let send = include_str!("../share/Send.swift")
        .replace("private nonisolated static func", "nonisolated static func")
        .replace("Bundle.main.object(forInfoDictionaryKey: ", "value(")
        .replace(
            "SecItemCopyMatching(query as CFDictionary, &found)",
            "keychain(query, &found)",
        );
    assert!(!send.contains("Bundle.main") && !send.contains("SecItemCopy"));
    let result = screen::compile_and_run(
        "share-send",
        &[
            ("Send.swift", &send),
            ("ShareSend.swift", include_str!("swift/ShareSend.swift")),
        ],
        &["-parse-as-library"],
    );
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}
