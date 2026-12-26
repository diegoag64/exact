use super::exercise_list_fixture;

#[test]
#[ignore = "checks native sheet allocations without a router"]
fn dialog_insets() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "DialogInsets",
            include_str!("dialog-insets.contract"),
            include_str!("DialogInsets.swift"),
        );
    }
}

#[test]
#[ignore = "checks fitted route heights and nested detents in AppKit windows"]
fn route_heights() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "RouteHeights",
            include_str!("route-heights.contract"),
            include_str!("RouteHeights.swift"),
        );
    }
}

#[test]
#[ignore = "edits a name and confirms an archive preference in native AppKit alerts"]
fn rename_alert() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "Rename",
            include_str!("rename.contract"),
            include_str!("Rename.swift"),
        );
    }
}

#[test]
#[ignore = "retires a queued prompt before AppKit presents its sheet"]
fn rename_retirement() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "RenameRetirement",
            include_str!("rename.contract"),
            include_str!("RenameRetirement.swift"),
        );
    }
}

#[test]
#[ignore = "opens two AppKit windows and records the element each suggests to VoiceOver"]
fn default_focus() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "DefaultFocus",
            include_str!("default-focus.contract"),
            include_str!("DefaultFocusWindow.swift"),
        );
    }
}

#[test]
#[ignore = "reads merged summaries in an AppKit window as their background and count change"]
fn merged_names() {
    exercise_list_fixture(
        false,
        "MergedNames",
        include_str!("merged-names.contract"),
        include_str!("MergedNamesWindow.swift"),
    );
}

#[test]
#[ignore = "runs an element's actions in an AppKit window while their button changes"]
fn access_actions() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "AccessActions",
            include_str!("access-actions.contract"),
            include_str!("AccessActionsWindow.swift"),
        );
    }
}

#[test]
#[ignore = "joins an element's actions and hides those of buttons that no window shows"]
fn access_shown() {
    for worker in [false, true] {
        exercise_list_fixture(
            worker,
            "AccessShown",
            include_str!("access-shown.contract"),
            include_str!("AccessShownWindow.swift"),
        );
    }
}
