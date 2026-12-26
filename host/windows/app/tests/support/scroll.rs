use super::*;

#[windows_core::implement(IUIAutomationPropertyChangedEventHandler)]
struct Changes(std::sync::mpsc::Sender<f64>);

impl IUIAutomationPropertyChangedEventHandler_Impl for Changes_Impl {
    fn HandlePropertyChangedEvent(
        &self,
        _: windows_core::Ref<IUIAutomationElement>,
        property: UIA_PROPERTY_ID,
        value: &windows::Win32::System::Variant::VARIANT,
    ) -> Result<()> {
        if property == UIA_ScrollVerticalScrollPercentPropertyId {
            let _ = self.0.send(f64::try_from(value)?);
        }
        Ok(())
    }
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_scroll_moves_only_the_requested_pane_and_axes() -> Result<()> {
    const PAGE: &str = r#"component App:
  view:
    column align-items="start":
      scroll aria-label="Map" width=200 height=100 overflow-x="auto" overflow-y="auto":
        box width=400 height=400 flex-shrink=0
      scroll aria-label="Notes" width=200 height=100:
        column width=200 height=200 flex-shrink=0:
          text "First"
          box height=120
          text "Last"
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        let pane = until("Map", || window.find("Map"));
        let map: IUIAutomationScrollPattern = pane.GetCurrentPatternAs(UIA_ScrollPatternId)?;
        assert!(map.CurrentHorizontallyScrollable()?.as_bool());
        assert!(map.CurrentVerticallyScrollable()?.as_bool());
        assert_eq!(map.CurrentHorizontalViewSize()?, 50.);
        assert_eq!(map.CurrentVerticalViewSize()?, 25.);
        let notes: IUIAutomationScrollPattern = window.pattern("Notes", UIA_ScrollPatternId);
        assert!(!notes.CurrentHorizontallyScrollable()?.as_bool());
        assert_eq!(
            notes.CurrentHorizontalScrollPercent()?,
            UIA_ScrollPatternNoScroll
        );
        assert_eq!(notes.CurrentHorizontalViewSize()?, 100.);
        assert!(window.find("Last").unwrap().CurrentIsOffscreen()?.as_bool());
        assert!(notes.SetScrollPercent(10., 100.).is_err());
        assert!(notes
            .Scroll(ScrollAmount_SmallIncrement, ScrollAmount_LargeIncrement)
            .is_err());
        assert!(map.SetScrollPercent(f64::NAN, 10.).is_err());
        assert!(map.SetScrollPercent(50., 101.).is_err());

        let (tx, rx) = std::sync::mpsc::channel();
        let changes: IUIAutomationPropertyChangedEventHandler = Changes(tx).into();
        window.client.AddPropertyChangedEventHandlerNativeArray(
            &pane,
            TreeScope_Element,
            None,
            &changes,
            &[UIA_ScrollVerticalScrollPercentPropertyId],
        )?;
        map.SetScrollPercent(50., 100.)?;
        let event = rx.recv_timeout(Duration::from_secs(8));
        window
            .client
            .RemovePropertyChangedEventHandler(&pane, &changes)?;
        assert_eq!(event.unwrap(), 100.);
        assert_eq!(map.CurrentHorizontalScrollPercent()?, 50.);
        assert_eq!(notes.CurrentVerticalScrollPercent()?, 0.);
        map.Scroll(ScrollAmount_SmallIncrement, ScrollAmount_LargeDecrement)?;
        until("line and page", || {
            let x = map.CurrentHorizontalScrollPercent().ok()?;
            let y = map.CurrentVerticalScrollPercent().ok()?;
            (x > 50. && x < 100. && y > 0. && y < 100.).then_some(())
        });
        map.Scroll(ScrollAmount_LargeDecrement, ScrollAmount_NoAmount)?;
        until("left edge", || {
            (map.CurrentHorizontalScrollPercent().ok()? == 0.).then_some(())
        });
        notes.SetScrollPercent(UIA_ScrollPatternNoScroll, 100.)?;
        until("last line visible", || {
            let last = window.find("Last")?;
            (!last.CurrentIsOffscreen().ok()?.as_bool()).then_some(())
        });
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-plain"), PAGE, check)
}

#[test]
#[ignore = "requires a signed-in Windows session for UI Automation"]
fn seeded_empty_pane_keeps_its_scroll_pattern() -> Result<()> {
    const PAGE: &str = r#"component App:
  state full = true
  action toggle:
    full = !full
  view:
    column align-items="start":
      button press=toggle:
        text "Toggle"
      text `Full ${full}`
      scroll aria-label="Items" width=200 height=100 overflow-x="auto" overflow-y="auto":
        if full:
          box width=400 height=400 flex-shrink=0
"#;
    unsafe fn check(desktop: &HSTRING, program: &Path) -> Result<()> {
        let window = Window::open(desktop, program)?;
        let pane = until("Items", || window.find("Items"));
        let scroll: IUIAutomationScrollPattern = pane.GetCurrentPatternAs(UIA_ScrollPatternId)?;
        let toggle: IUIAutomationInvokePattern = window.pattern("Toggle", UIA_InvokePatternId);
        assert_eq!(scroll.CurrentVerticalViewSize()?, 25.);
        let (tx, rx) = std::sync::mpsc::channel();
        let changes: IUIAutomationPropertyChangedEventHandler = Changes(tx).into();
        window.client.AddPropertyChangedEventHandlerNativeArray(
            &pane,
            TreeScope_Element,
            None,
            &changes,
            &[UIA_ScrollVerticalScrollPercentPropertyId],
        )?;
        toggle.Invoke()?;
        window.shows("Full false");
        assert_eq!(
            scroll.CurrentVerticalScrollPercent()?,
            UIA_ScrollPatternNoScroll
        );
        assert_eq!(
            scroll.CurrentHorizontalScrollPercent()?,
            UIA_ScrollPatternNoScroll
        );
        assert_eq!(scroll.CurrentHorizontalViewSize()?, 100.);
        assert_eq!(scroll.CurrentVerticalViewSize()?, 100.);
        assert!(!scroll.CurrentHorizontallyScrollable()?.as_bool());
        assert!(!scroll.CurrentVerticallyScrollable()?.as_bool());
        let _: IUIAutomationScrollPattern = pane.GetCurrentPatternAs(UIA_ScrollPatternId)?;
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(8)).unwrap(),
            UIA_ScrollPatternNoScroll
        );
        toggle.Invoke()?;
        window.shows("Full true");
        let restored = rx.recv_timeout(Duration::from_secs(8));
        window
            .client
            .RemovePropertyChangedEventHandler(&pane, &changes)?;
        assert_eq!(restored.unwrap(), 0.);
        assert_eq!(scroll.CurrentVerticalViewSize()?, 25.);
        assert_eq!(scroll.CurrentHorizontalViewSize()?, 50.);
        scroll.SetScrollPercent(100., 100.)?;
        until("restored pane scrolls", || {
            (scroll.CurrentVerticalScrollPercent().ok()? == 100.).then_some(())
        });
        window.close()
    }
    packaged(env!("CARGO_BIN_EXE_exact-windows-plain"), PAGE, check)
}
