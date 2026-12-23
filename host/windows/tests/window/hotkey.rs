use exact_windows::{Answer, Calls, Display, Sources};

const GRANTED: usize = 0;
const NO_GRANT: usize = 1;
const NO_COMMANDS: usize = 2;
const WRONG_CHORD: usize = 3;
const SCROLLED: usize = 4;
#[cfg(feature = "fields")]
const TWO_INPUTS: usize = 5;

struct App<const CASE: usize>;

impl<const CASE: usize> Calls for App<CASE> {
    fn call(&mut self, _: &str, _: &[exact_plan::Value], _: Answer) {
        unreachable!()
    }
}

impl<const CASE: usize> Sources for App<CASE> {
    const NAMES: &'static [&'static str] = &[];
    const COMMAND_BUTTONS: bool = CASE != NO_COMMANDS;
    const SCROLL_BUTTONS: bool = CASE == SCROLLED;
    #[cfg(feature = "fields")]
    const INPUTS: usize = if CASE == TWO_INPUTS { 2 } else { 0 };
    const MANIFEST: Option<&'static str> = match CASE {
        NO_GRANT => Some(r#"{"grants":["net.fetch"]}"#),
        _ => Some(r#"{"grants":["device.global-shortcuts"]}"#),
    };
    const GLOBAL_SHORTCUT: Option<&'static str> = Some(match CASE {
        WRONG_CHORD => "Control+PrintScreen",
        _ => "PrintScreen",
    });
}

fn open<const CASE: usize>(view: &str) -> Result<Display<App<CASE>>, String> {
    let source = format!(
        r#"component App:
  state count = 0
  state keys = ""
  action add:
    keys = `F${{count}}`
    count = count + 1
  view:
    column:
      text "Press PrintScreen"
{view}
"#
    );
    let plan = contract::compile(&source).unwrap();
    Display::with_calls(plan, App, (320, 240), 96, || {})
}

fn boot<const CASE: usize>(shortcuts: &str) -> Result<Display<App<CASE>>, String> {
    open(&format!(
        r#"      button "Add" press=add aria-keyshortcuts={shortcuts}"#
    ))
}

fn refusal<const CASE: usize>(shortcuts: &str) -> String {
    boot::<CASE>(shortcuts).err().unwrap()
}

#[test]
fn seeded_a_global_shortcut_needs_a_grant_and_a_command_before_a_window() {
    let named = r#""F5 PrintScreen""#;
    boot::<GRANTED>(named).unwrap();
    open::<GRANTED>(
        r#"      button "Add" press=add appearance="none" aria-keyshortcuts="PrintScreen""#,
    )
    .unwrap();
    boot::<GRANTED>(r#"(count == 0 ? "PrintScreen" : "F5")"#).unwrap();
    // An action can still supply this name.
    boot::<GRANTED>("keys").unwrap();
    for other in [r#""F5""#, r#""Control+Shift+PrintScreen""#] {
        let unused = refusal::<GRANTED>(other);
        assert!(unused.contains("aria-keyshortcuts"), "{unused}");
    }
    let grant = refusal::<NO_GRANT>(named);
    assert!(grant.contains("device.global-shortcuts"), "{grant}");
    let commands = refusal::<NO_COMMANDS>(named);
    assert!(commands.contains("COMMAND_BUTTONS"), "{commands}");
    let chord = refusal::<WRONG_CHORD>(r#""Control+PrintScreen""#);
    assert!(chord.contains("GLOBAL_SHORTCUT"), "{chord}");
    let scrolled = r#"      scroll height=40:
        button "Add" press=add aria-keyshortcuts="PrintScreen""#;
    let inert = r#"      button "Add" aria-keyshortcuts="PrintScreen""#;
    for view in [scrolled, inert] {
        let hidden = open::<GRANTED>(view).err().unwrap();
        assert!(hidden.contains("aria-keyshortcuts"), "{hidden}");
    }
    open::<SCROLLED>(scrolled).unwrap();
    #[cfg(feature = "fields")]
    {
        let inputs = refusal::<TWO_INPUTS>(named);
        assert!(inputs.contains("at most one input"), "{inputs}");
    }
}
