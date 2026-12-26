use super::*;

#[test]
#[ignore = "builds Product Tabs and exercises its controls in AppKit offscreen"]
fn selecting_a_product_section_in_appkit() {
    let ws = workspace_root();
    let out = ws.join("target/macos-tab-window");
    let home = exercise_window(
        &ws.join("apps/product-tabs"),
        &out,
        "Product",
        include_str!("TabWindow.swift"),
        false,
    );
    fs::copy(home.path().join("tabs.png"), out.join("tabs.png")).unwrap();
}

#[test]
#[ignore = "drives symbol segments, an optional date and a pulled list in AppKit offscreen"]
fn choices_dates_and_refresh_use_the_controls_of_appkit() {
    let out = workspace_root().join("target/macos-choices-window");
    let home = exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tabs/choices"),
        &out,
        "Choices",
        include_str!("ChoicesWindow.swift"),
        false,
    );
    for name in ["choices.png", "dated.png"] {
        fs::copy(home.path().join(name), out.join(name)).unwrap();
    }
}

#[test]
#[ignore = "drives the sidebar of a Mac window with symbol tabs in AppKit"]
fn the_root_tabs_are_a_sidebar_of_the_window() {
    let out = workspace_root().join("target/macos-sidebar-window");
    let home = exercise_window(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/tabs/sidebar"),
        &out,
        "Sidebar",
        include_str!("SidebarWindow.swift"),
        true,
    );
    fs::copy(home.path().join("tabs.png"), out.join("tabs.png")).unwrap();
}
