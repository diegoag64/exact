#[path = "../navigation_forms/observer.rs"]
mod observer;

use exact_apple_tool::{build, root, simulator::simctl, Result};

struct Device(String);

impl Drop for Device {
    fn drop(&mut self) {
        let _ = simctl(&["shutdown", &self.0]);
        let _ = simctl(&["delete", &self.0]);
    }
}

#[test]
#[ignore = "turns the tab bar into a sidebar on owned simulators"]
fn a_person_turns_the_tab_bar_into_a_sidebar() -> Result<()> {
    let source = root().join("apple/tool/tests/navigation/sidebar/app.contract");
    let product = build::build_simulator_app("sidebar", &source)?;
    for kind in ["iPhone 17", "iPad Pro 11-inch (M5)"] {
        let out = build::product_directory("ui-tests").join("sidebar");
        let device = Device(simctl(&["create", "exact3-sidebar", kind])?);
        simctl(&["bootstatus", &device.0, "-b"])?;
        observer::install(&device.0, &product.bundle)?;
        let swift = include_str!("sidebar/Observe.swift");
        let log = observer::observe(&device.0, &out, swift, "Test Case")?;
        let passed = |line: &str| line.contains("testTabs") && line.contains("passed");
        assert!(log.lines().any(passed), "{kind}");
    }
    Ok(())
}
