//! What a target does not do, and what to write instead.

use super::*;

/// The targets that have a feature, and their names in a message.
type Hosts = (&'static [&'static str], &'static str);
const IOS: Hosts = (&["ios"], "an iOS");
const APPLE: Hosts = (&["ios", "macos"], "an iOS or macOS");
const APPLE_AND_WEB: Hosts = (&["ios", "macos", "web"], "an iOS, macOS or web");

/// What the UIKit and AppKit hosts do, some of it also in a browser.
pub(crate) struct AppleOnly {
    hosts: Hosts,
    pub(super) used: fn(&Plan) -> bool,
    pub(crate) site: fn(&contract_lower::Sites) -> Option<Span>,
    /// What another target does, and the remedy.
    message: &'static str,
}

pub(crate) const APPLE_ONLY: [AppleOnly; 12] = [
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::button_role,
        site: |sites| sites.button_role,
        message: "has no system toolbar buttons. Name the words to show there, such as `-exact-fallback-title=\"Done\"`",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::button_spinner,
        site: |sites| sites.button_spinner,
        message: "cannot show a `progress` in a native button. Put it beside the button",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::default_focus,
        site: |sites| sites.default_focus,
        message: "cannot suggest where a screen reader starts. Remove `-exact-accessibility-default-focus`",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::input_labels,
        site: |sites| sites.input_labels,
        message: "takes no other spoken names for a button. Remove `-exact-input-labels` and keep one concise `aria-label`",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::slider_neutral,
        site: |sites| sites.neutral_value,
        message: "fills a slider from `min`. Remove `-exact-neutral-value`",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::needs_stepper,
        site: |sites| sites.stepper,
        message: "has no native stepper. Remove `appearance=\"-exact-stepper\"` to show a slider",
    },
    AppleOnly {
        hosts: IOS,
        used: exact_core_plan::activation_point,
        site: |sites| sites.activation_point,
        message: "has no touch of VoiceOver to place. Remove `-exact-accessibility-activation-point`",
    },
    AppleOnly {
        hosts: APPLE,
        used: exact_core_plan::critical_alert,
        site: |sites| sites.severity,
        message: "has no caution symbol for an alert. Remove `-exact-severity`",
    },
    AppleOnly {
        hosts: APPLE_AND_WEB,
        used: exact_core_plan::alert_icon,
        site: |sites| sites.alert_icon,
        message: "has no place for a picture in an alert. Remove the `image`",
    },
    AppleOnly {
        hosts: APPLE_AND_WEB,
        used: exact_core_plan::speak_as,
        site: |sites| sites.speak_as,
        message: "cannot say how a screen reader reads a text. Remove `speak-as`",
    },
    AppleOnly {
        hosts: APPLE_AND_WEB,
        used: exact_core_plan::app_region,
        site: |sites| sites.app_region,
        message: "moves a window by its title bar alone. Remove `app-region`",
    },
    AppleOnly {
        hosts: APPLE_AND_WEB,
        used: exact_core_plan::access_details,
        site: |sites| sites.access_details,
        message: "cannot offer a list as the details of an element. Remove `aria-details`, and keep the list where a screen reader reaches it",
    },
];

impl AppleOnly {
    pub(crate) fn refusal(&self, target: &str, span: Span) -> Option<CompileError> {
        let (targets, entries) = self.hosts;
        (!targets.contains(&target)).then(|| {
            let message = format!("`{target}` {}, or use it in {entries} entry.", self.message);
            contract_lower::LowerError {
                id: "lower-attr-tag",
                span,
                message,
            }
            .into()
        })
    }
}

pub(crate) fn access_actions_refusal(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "web" | "ios" | "macos" | "android")).then(|| contract_lower::LowerError {
        id: "lower-attr-tag",
        span,
        message: format!("`{target}` cannot offer another button's press on an element. Remove `aria-actions`. The buttons it names stay available on their own."),
    }.into())
}

pub(crate) fn text_language_refusal(target: &str, span: Span) -> Option<CompileError> {
    let follows = matches!(target, "web" | "ios" | "macos" | "linux" | "android");
    (!follows).then(|| contract_lower::LowerError {
        id: "lower-attr-tag",
        span,
        message: format!("`{target}` cannot choose glyphs and line breaks by `lang`. Remove `lang` to use the system's language. The web, iOS, macOS, Linux and Android typeset a text in the language of the nearest `lang`."),
    }.into())
}

/// What a target does with the `list` of a range, or of a text field.
pub(crate) fn suggestions_refusal(target: &str, range: bool, span: Span) -> Option<CompileError> {
    let (hosts, remedy) = if range {
        ("The web and Linux mark", "`{target}` draws a slider without marks. Remove `list`: the slider moves by `step` without it")
    } else {
        ("The web offers", "`{target}` offers no suggestions for a text field. Remove `list` and show a `button` for each suggestion below the field")
    };
    let shown = target == "web" || range && target == "linux";
    (!shown).then(|| {
        contract_lower::LowerError {
            id: "lower-attr-tag",
            span,
            message: format!(
                "{}. {hosts} the `option`s of the `datalist`.",
                remedy.replace("{target}", target)
            ),
        }
        .into()
    })
}

/// The first refused `list` of a saved plan, which has no source.
pub(crate) fn saved_suggestions_refusal(plan: &Plan, target: &str) -> Option<CompileError> {
    [true, false]
        .into_iter()
        .filter(|&range| exact_core_plan::suggests(plan, range))
        .find_map(|range| suggestions_refusal(target, range, Span::default()))
}

pub(crate) fn reminder_refusal(plan: &Plan, target: &str) -> Option<CompileError> {
    let message = if !matches!(target, "android" | "linux") && local::routed_reminders(plan) {
        format!("Remove tapUrl from scheduleLocal on {target}. Only Android and Linux open reminder paths.")
    } else {
        // Another target has no `scheduleLocal`, which its own refusal names.
        let shows_at_once = matches!(target, "android" | "linux" | "web");
        let mut times = local::REMINDER_TIMES.iter();
        let time = times.find(|option| shows_at_once && local::reminds_with(plan, option))?;
        format!("Remove `{time}` from scheduleLocal on {target}, or make the call under `if page.platform == \"ios\":`, where `page` is the resource `exactPage()`. On {target} a reminder shows when the call runs.")
    };
    Some(name_error(
        "contract-module-target-unsupported",
        message,
        Span::default(),
    ))
}

/// The remedy for a clipboard call on a host that does not answer it yet.
pub(crate) fn clipboard_refusal(package: &str, operation: &str, target: &str) -> Option<String> {
    use local::clipboard::{CHANGES, HAS_WEB_URL, READ_TEXT, WRITE_HTML, WRITE_URL};
    if package != CLIPBOARD {
        return None;
    }
    let paste = match target {
        "windows" => "let a person paste into a text field",
        "ios" | "macos" | "android" | "web" => {
            "always show the button that pastes, and call `readText` from it"
        }
        "linux" => "follow `clipboardKinds`, which tells whether there is text to paste",
        _ => return None,
    };
    let copy = match target {
        "windows" => "copy the text with `copyText`",
        _ => "copy the text with `writeText`",
    };
    let (hosts, instead) = match (operation, target) {
        (WRITE_HTML | WRITE_URL, "web" | "linux") | (CHANGES, "linux") => return None,
        (HAS_WEB_URL, "ios" | "macos") => return None,
        (HAS_WEB_URL, _) => ("iOS and macOS", paste),
        (READ_TEXT, "windows") => ("iOS, macOS, Android, Linux and the web", paste),
        (WRITE_HTML | WRITE_URL, _) => ("Linux and the web", copy),
        (CHANGES, _) => ("Linux", paste),
        _ => return None,
    };
    let yet = match target {
        "web" => ", because a page can learn what the clipboard holds only by asking to read it",
        _ if operation == HAS_WEB_URL => "",
        _ => " yet",
    };
    Some(format!(
        "`{operation}` from `@exact/clipboard` is not available on `{target}`{yet}. It works on {hosts}. On `{target}`, {instead}."
    ))
}

pub(crate) fn scroll_clip_margin_refusal(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "web" | "android")).then(|| contract_lower::LowerError {
        id: "lower-attr-tag",
        span,
        message: format!("`{target}` cuts the content of a `scroll` at its edges. Remove `-exact-scroll-clip-margin` and leave room for a shadow inside the `scroll`, such as `padding-top=8 padding-bottom=8`, which makes it 16 taller. The web and Android draw past the edges."),
    }.into())
}

pub(crate) fn form_width_refusal(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "ios" | "macos" | "web")).then(|| name_error(
        "route-sizing",
        format!("`{target}` cannot set a form sheet’s preferred width. Omit `width` to use the platform size."),
        span,
    ))
}

pub(crate) fn list_action_refusal(target: &str, span: Span) -> Option<CompileError> {
    (!matches!(target, "ios" | "macos")).then(|| contract_lower::LowerError {
        id: "lower-handler-type", span,
        message: format!("`{target}` cannot complete a `ListActionEvent`. Pass the row key to an explicit button, for example `press=archive(card.id)` with `action archive(id: string)`, and send `archiveCards([id])`."),
    }.into())
}

pub(crate) fn can_select_rows(target: &str) -> bool {
    matches!(target, "ios" | "macos")
}

pub(crate) fn list_selection_refusal(target: &str, span: Span) -> CompileError {
    contract_lower::LowerError {
        id: "lower-attr-tag",
        message: format!("List `bind` is unavailable on `{target}`. Remove `bind`, keep selected IDs in app state and use a button to toggle each row."),
        span,
    }.into()
}

/// Only the Apple hosts hide a split's pane and hear the system hide it.
pub(crate) fn pane_choice_refusal(target: &str, name: &str, span: Span) -> Option<CompileError> {
    let read = if can_read_split(target) {
        " `splitCollapsed` tells whether the split shows one column."
    } else {
        ""
    };
    (!matches!(target, "ios" | "macos")).then(|| {
        let message =
            format!("`{target}` cannot hide a split's pane. Keep {name} for iOS and macOS.{read}");
        name_error("route-split-target", message, span)
    })
}

pub use exact_core_plan::{binds_dialog, closes_bound_dialog};

pub(crate) fn can_bind_dialog(target: &str) -> bool {
    matches!(
        target,
        "web" | "ios" | "macos" | "android" | "linux" | "windows"
    )
}

pub(crate) fn dialog_bind_refusal(target: &str, span: Span) -> CompileError {
    contract_lower::LowerError {
        id: "lower-attr-tag",
        message: format!(
            "`{target}` does not support dialog `bind`. Use an explicit confirmation view."
        ),
        span,
    }
    .into()
}

pub(crate) fn can_read_split(target: &str) -> bool {
    matches!(target, "ios" | "macos" | "linux" | "windows" | "web")
}

pub(crate) fn package_usage<'a>(package: &str, names: impl Iterator<Item = &'a str>) -> String {
    let calls = names.collect::<Vec<_>>();
    if calls.is_empty() {
        format!("`{package}`")
    } else {
        format!("`{package}` ({})", calls.join(", "))
    }
}

pub(crate) fn browser_refusal(target: &str) -> String {
    format!("`Browser` from `@exact/webview` is unavailable on `{target}`. Remove the view and its commands or build a standalone macOS app.")
}
