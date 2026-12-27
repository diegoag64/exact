//! Arranged panes, the guide of a bar and system margins on a simulated folding phone
//! (LLP 1245.000, LLP 1263.000).
#![cfg(target_os = "macos")]

#[path = "navigation_forms/observer.rs"]
mod observer;
#[path = "support/own_simulator.rs"]
mod own_simulator;

use exact_apple_tool::{build, root, Result};
use std::fs;

#[test]
#[ignore = "folds an owned iPhone Duo simulator"]
fn panes_bar_and_margins_follow_the_fold() -> Result<()> {
    let tests = root().join("apple/tool/tests/duo_panes");
    let product = build::build_simulator_app("duo-panes", &tests.join("app/app.contract"))?;
    let out = build::product_directory("ui-tests").join("duo-panes");
    let phone = own_simulator::acquire_duo_or_ios_simulator().ok_or("no iOS runtime")?;
    observer::install(&phone.udid, &product.bundle)?;
    let source = fs::read_to_string(tests.join("Fold.swift")).map_err(|e| e.to_string())?;
    let source = source.replace("BUNDLE_ID", &product.identifier);
    let log = observer::observe(&phone.udid, &out, &source, "DUO")?;
    for name in [
        "testPanes",
        "testLooks",
        "testStripOverPlayer",
        "testFit",
        "testStrip",
        "testMargins",
    ] {
        let passed = |line: &str| line.contains(&format!(" {name}]")) && line.contains("passed");
        assert!(log.lines().any(passed), "{name}");
    }
    Ok(())
}
