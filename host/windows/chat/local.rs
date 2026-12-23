#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

#[cfg(any(windows, test))]
mod service;

#[cfg(any(windows, test))]
fn app() -> Result<(exact_plan::Plan, service::Session), String> {
    let plan =
        exact_plan::Plan::decode(include_bytes!(concat!(env!("OUT_DIR"), "/local-chat.plan")))
            .map_err(|e| format!("Cannot load Local Chat: {e:?}"))?;
    let read = exact_windows::LocalGet {
        url: "http://127.0.0.1:11434/api/tags".into(),
        manifest: include_str!("../../../apps/local-chat/app.json").into(),
    };
    let form = exact_windows::LocalForm {
        read,
        post: "http://127.0.0.1:11434/api/chat".into(),
    };
    let endpoint = service::Session::new(&plan, form)?;
    Ok((plan, endpoint))
}

#[cfg(windows)]
fn main() -> Result<(), String> {
    let (plan, endpoint) = app()?;
    exact_windows::run_with_calls(plan, endpoint)
}

#[cfg(not(windows))]
fn main() -> Result<(), String> {
    Err("Run Local Chat on Windows.".into())
}

#[cfg(test)]
#[path = "../tests/chat/catalogue.rs"]
mod catalogue;
