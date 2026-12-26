//! A plain `textarea` in the packaged program.
use super::*;

/// The first line that the editor has drawn. It is empty while a drawing is due.
unsafe fn first_line(client: &IUIAutomation, editor: HWND) -> Option<String> {
    let element = client.ElementFromHandle(editor).ok()?;
    let text: IUIAutomationTextPattern = element.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
    let shown = text.GetVisibleRanges().ok()?.GetElement(0).ok()?;
    let shown = shown.GetText(-1).ok()?.to_string();
    Some(shown.lines().next()?.trim_end().to_owned())
}

/// Where the page of a window starts on the display.
unsafe fn corner(window: &Window) -> POINT {
    let mut corner = POINT::default();
    let found = windows::Win32::Graphics::Gdi::ClientToScreen(window.hwnd, &mut corner);
    assert!(found.as_bool());
    corner
}

/// Turn the wheel by one notch over the editor, near the page's corner.
unsafe fn turn(window: &Window, editor: HWND, up: bool) {
    let POINT { x, y } = corner(window);
    let by = if up { 120 } else { -120i32 };
    let by = WPARAM((by as u32 as usize) << 16 & 0xffff_ffff);
    let at = LPARAM(((y + 60) as isize) << 16 | (x + 60) as u16 as isize);
    SendMessageW(editor, WM_MOUSEWHEEL, Some(by), Some(at));
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_textarea_reveals_the_caret_after_an_app_rewrite() -> Result<()> {
    const PAGE: &str = r#"component App:
  state note = ""
  action write(v: string):
    note = v.toUpperCase()
  view:
    scroll width=300 height=200:
      textarea value=note input=write aria-label="Note" width=200 height=600 flex-shrink=0
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        until("Note", || window.find("Note")).SetFocus()?;
        let editor = until("the editor", || {
            let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            IsWindowVisible(child).as_bool().then_some(child)
        });
        let page = corner(&window).y;
        let top = || {
            let mut area = RECT::default();
            GetWindowRect(editor, &mut area).ok()?;
            Some(area.top - page)
        };
        until("the first row to leave the port", || {
            turn(&window, editor, false);
            top().filter(|&y| y < 0)
        });
        PostMessageW(Some(editor), WM_CHAR, WPARAM(b'a' as usize), LPARAM(1))?;
        let note: IUIAutomationValuePattern = window.pattern("Note", UIA_ValuePatternId);
        until("the app rewrite", || {
            (note.CurrentValue().ok()?.to_string() == "A").then_some(())
        });
        until("the rewritten caret to return", || {
            top().filter(|&y| y >= 0)
        });
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_client_writes_lines_through_the_textarea_value_pattern() -> Result<()> {
    const PAGE: &str = r#"component App:
  state note = ""
  action write(v: string):
    note = v
  view:
    column:
      textarea value=note input=write aria-label="Note" width=200 height=90
      input aria-label="Other"
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        let note: IUIAutomationValuePattern = window.pattern("Note", UIA_ValuePatternId);
        let lines = BSTR::from("one\r\ntwo");
        note.SetValue(&lines)?;
        until("normalized lines", || {
            (note.CurrentValue().ok()?.to_string() == "one\ntwo").then_some(())
        });
        let other: IUIAutomationValuePattern = window.pattern("Other", UIA_ValuePatternId);
        assert!(other.SetValue(&lines).is_err());
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_typing_goes_on_when_the_app_rewrites_a_textarea_and_its_label() -> Result<()> {
    const PAGE: &str = r#"component App:
  state note = ""
  action write(v: string):
    note = v.toUpperCase()
  view:
    scroll width=300 height=200:
      textarea value=note input=write aria-label=`Note ${note.length}` width=200 height=90
      text `Holds ${note}`
      box width=20 height=2000
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        until("the field", || window.find("Note 0")).SetFocus()?;
        let mut old = HWND::default();
        for (key, held) in ["", "A", "AB", "ABC"].into_iter().enumerate() {
            // Each write also changes the label, which takes another editor.
            let editor = until("the next editor", || {
                let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
                let next = child != old && IsWindowVisible(child).as_bool();
                let drawn = held.is_empty() || first_line(&window.client, child)? == held;
                (next && drawn).then_some(child)
            });
            if !held.is_empty() {
                window.shows(&format!("Holds {held}"));
            }
            if held.len() < 3 {
                let key = WPARAM(usize::from(b'a') + key);
                PostMessageW(Some(editor), WM_CHAR, key, LPARAM(1))?;
            }
            old = editor;
        }
        // The text fits, so the wheel over it turns the page.
        let holds = until("the text", || window.find("Holds ABC"));
        let before = holds.CurrentBoundingRectangle()?.top;
        let down = WPARAM((-120i32 as u32 as usize) << 16 & 0xffff_ffff);
        until("the page to scroll", || {
            let editor = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            let mut over = RECT::default();
            GetWindowRect(editor, &mut over).ok()?;
            let at = LPARAM(((over.top + 4) as isize) << 16 | (over.left + 4) as isize);
            SendMessageW(editor, WM_MOUSEWHEEL, Some(down), Some(at));
            let holds = window.find("Holds ABC")?;
            (holds.CurrentBoundingRectangle().ok()?.top < before).then_some(())
        });
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), PAGE, check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_a_textarea_returns_to_the_line_it_was_left_at() -> Result<()> {
    const PAGE: &str = r#"component App:
  state note = "NOTE"
  state size = 0
  action write(v: string):
    note = v
    size = v.length
  view:
    column gap=8 align-items="start":
      textarea value=note input=write aria-label="Note" width=200 height=90
      input aria-label="Other"
      text `Size ${size}`
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        let focus = |name: &str, old: HWND| {
            until(name, || window.find(name)).SetFocus().unwrap();
            until("the editor", || {
                let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
                (child != old && IsWindowVisible(child).as_bool()).then_some(child)
            })
        };
        let top = |editor, line: &str| {
            until(line, || {
                first_line(&window.client, editor).filter(|l| l == line)
            })
        };
        let note = focus("Note", HWND::default());
        top(note, "row 0");
        let down = WPARAM((-120i32 as u32 as usize) << 16 & 0xffff_ffff);
        for _ in 0..3 {
            SendMessageW(note, WM_MOUSEWHEEL, Some(down), None);
        }
        let left = until("a later row", || {
            first_line(&window.client, note).filter(|l| l != "row 0")
        });
        let other = focus("Other", note);
        let note = focus("Note", other);
        top(note, &left);
        // Typing goes to the caret, which is still at the start, and shows it.
        for key in ['x', '\r'] {
            let (message, key) = match key {
                '\r' => (WM_KEYDOWN, 0x0d),
                key => (WM_CHAR, key as usize),
            };
            PostMessageW(Some(note), message, WPARAM(key), LPARAM(1))?;
        }
        window.shows(&format!("Size {}", lines().encode_utf16().count() + 2));
        top(note, "x");
        window.close()
    }
    fn lines() -> String {
        (0..40).map(|n| format!("row {n}\n")).collect()
    }
    let page = PAGE.replace("NOTE", &lines().replace('\n', "\\n"));
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), &page, check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_the_page_follows_the_caret_and_not_a_write_of_the_apps_own() -> Result<()> {
    const PAGE: &str = r#"component App:
  state note = "NOTE"
  state asked = 0
  action write(v: string):
    note = v
  action rewrite:
    note = `new\n${note}`
  action ask:
    asked = asked + 1
  view:
    scroll width=300 height=200:
      text `Asked ${asked}`
      textarea value=note input=write aria-label="Note" width=200 height=800 flex-shrink=0
      button press=rewrite:
        text "Write"
      button press=ask:
        text "Ask"
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        const PAGE_DOWN: (usize, isize) = (0x22, 0x51);
        let window = Window::open(desktop, program)?;
        until("Note", || window.find("Note")).SetFocus()?;
        let editor = until("the editor", || {
            let child = FindWindowExW(Some(window.hwnd), None, None, None).ok()?;
            IsWindowVisible(child).as_bool().then_some(child)
        });
        let page = corner(&window).y;
        let top = || {
            let mut area = RECT::default();
            GetWindowRect(editor, &mut area).unwrap();
            area.top - page
        };
        let first = |line: &str| {
            let mut seen = None;
            let found = soon(|| {
                seen = first_line(&window.client, editor);
                (seen.as_deref() == Some(line)).then_some(())
            });
            assert!(
                found.is_some(),
                "{seen:?} is first, not {line:?}, at {}",
                top()
            );
        };
        first("row 0");
        let shown = top();
        assert!(shown >= 0, "the page shows the end of the field");
        key(editor, PAGE_DOWN)?;
        until("the page to follow the caret", || (top() < 0).then_some(()));
        until("the start of the page", || {
            turn(&window, editor, true);
            (top() > shown).then_some(())
        });
        let start = area(&window, "Asked 0");
        // This puts the caret at the end of the text, below the page's edge.
        window.press("Write")?;
        first("new");
        window.press("Ask")?;
        window.shows("Asked 1");
        assert_eq!(area(&window, "Asked 1"), start, "the page moved");
        window.close()
    }
    let rows: String = (0..30).map(|n| format!("row {n}\\n")).collect();
    let page = PAGE.replace("NOTE", &rows);
    packaged(env!("CARGO_BIN_EXE_exact-windows-standard"), &page, check)
}
