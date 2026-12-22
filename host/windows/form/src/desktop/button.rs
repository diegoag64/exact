//! Keep one native button for the lifetime of each fixed press target.
use super::*;
use exact_windows_form::ButtonId;
use windows_core::HSTRING;

// Keep application IDs separate from field commands and the system menu.
#[cfg(feature = "apps")]
const FIRST: usize = 0x1000;

#[cfg(any(feature = "apps", feature = "documents"))]
pub(super) unsafe fn control_key(msg: &MSG) -> bool {
    msg.message == WM_KEYDOWN
        && GetKeyState(VK_CONTROL.0.into()) < 0
        && GetKeyState(VK_MENU.0.into()) >= 0
}

#[cfg(any(feature = "apps", feature = "documents"))]
impl Window {
    #[cfg(feature = "apps")]
    pub(super) unsafe fn attach_menu(&self, items: Menu, revision: u64) -> Result<()> {
        use windows_core::Owned;
        if items.len() > 0xf000 - FIRST {
            return Err(E_INVALIDARG.into());
        }
        let bar = Owned::new(CreateMenu()?);
        for (title, names) in [
            (w!("&File"), ["file", "app"]),
            (w!("&Edit"), ["edit", ""]),
            (w!("&View"), ["view", ""]),
            (w!("&Help"), ["help", "about"]),
        ] {
            let popup = Owned::new(CreatePopupMenu()?);
            if names[0] == "edit" {
                for (id, label, key, _) in Control::edit_items(None) {
                    if !items.iter().any(|item| item.3 == Some(key)) {
                        AppendMenuW(*popup, MF_GRAYED, id as usize, label)?;
                    }
                }
            }
            for (i, (_, group, caption, key)) in items.iter().enumerate() {
                if names.contains(&group.as_str()) {
                    let mut text = caption.replace('&', "&&");
                    if let Some(k) = key {
                        text.push_str(&format!("\tCtrl+{}", char::from(*k)));
                    }
                    let label = HSTRING::from(format!("&{text}"));
                    AppendMenuW(*popup, MF_STRING, FIRST + i, &label)?;
                }
            }
            if GetMenuItemCount(Some(*popup)) > 0 {
                AppendMenuW(*bar, MF_POPUP, popup.0 as usize, title)?;
                std::mem::forget(popup);
            }
        }
        SetMenu(self.hwnd, Some(*bar))?;
        std::mem::forget(bar);
        self.menu.set((items, revision)).map_err(|_| E_FAIL.into())
    }

    pub(super) unsafe fn prepare_edit(&self, popup: HMENU) -> Result<()> {
        self.edit_target.take();
        let field = self.field(GetFocus());
        let active = match field.as_deref() {
            Some(f) if !self.closing() && f.prepare_command(self)? => {
                self.edit_target
                    .set(f.store().edit_target().map(|t| (f.hwnd, t)));
                Some(f)
            }
            _ => None,
        };
        #[cfg(feature = "documents")]
        if self.document {
            let enabled = match active {
                Some(f) => !f.store().is_read_only() && f.store().markdown()?.is_some(),
                None => false,
            };
            for (id, _) in Control::markdown_commands() {
                let _ = EnableMenuItem(popup, id, if enabled { MF_ENABLED } else { MF_GRAYED });
            }
            return Ok(());
        }
        for (id, _, _, enabled) in Control::edit_items(active) {
            let _ = EnableMenuItem(popup, id, if enabled { MF_ENABLED } else { MF_GRAYED });
        }
        Ok(())
    }

    #[cfg(feature = "apps")]
    pub(super) unsafe fn menu_command(&self, id: usize) -> Result<()> {
        let (items, displayed) = self.menu.get().unwrap();
        if self.closing() {
            return Ok(());
        }
        // Opening a popup can pump field input before WM_COMMAND arrives.
        let captured = self.edit_target.take();
        if let Some(item) = items.get(id.wrapping_sub(FIRST)) {
            return self.post_action(Event::Press(item.0, *displayed));
        }
        if let (Some(f), Some((hwnd, target))) = (self.field(GetFocus()), captured) {
            if f.hwnd == hwnd
                && f.store().edit_target().as_ref() == Some(&target)
                && GetMenuState(GetMenu(self.hwnd), id as u32, MF_BYCOMMAND)
                    & (MF_GRAYED | MF_DISABLED).0
                    == 0
            {
                f.menu_with(self, LPARAM(-1), |_, _| {
                    (f.store().edit_target() == Some(target))
                        .then_some(id as u32)
                        .unwrap_or(0)
                })?;
            }
        }
        Ok(())
    }

    #[cfg(feature = "apps")]
    pub(super) unsafe fn menu_key(&self, msg: &MSG) -> Result<bool> {
        let Some((items, _)) = self.menu.get() else {
            return Ok(false);
        };
        if control_key(msg) && msg.hwnd == GetFocus() && GetKeyState(VK_SHIFT.0.into()) >= 0 {
            let key = u8::try_from(msg.wParam.0).ok();
            if let Some(i) = items.iter().position(|i| key.is_some() && i.3 == key) {
                if msg.lParam.0 & (1 << 30) == 0 {
                    self.menu_command(FIRST + i)?;
                }
                return Ok(true);
            }
        }
        Ok(false)
    }
}

pub(super) struct PushButton<T = ButtonId> {
    pub hwnd: HWND,
    pub id: T,
    pub(super) area: Cell<RECT>,
    font: Cell<HFONT>,
    typography: Cell<Option<(u32, f32)>>,
}

impl<T> PushButton<T> {
    pub(super) unsafe fn labeled(parent: HWND, caption: &str, id: T) -> Result<Self> {
        // Escape ampersands so Windows displays the authored text literally.
        let caption = HSTRING::from(caption.replace('&', "&&"));
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("BUTTON"),
            &caption,
            WS_CHILD | WS_TABSTOP | WINDOW_STYLE(BS_NOTIFY as u32),
            0,
            0,
            0,
            0,
            Some(parent),
            None,
            Some(GetModuleHandleW(None)?.into()),
            None,
        )?;
        Ok(Self {
            hwnd,
            id,
            area: Cell::default(),
            font: Cell::default(),
            typography: Cell::default(),
        })
    }

    pub fn invalidate_font(&self) {
        self.typography.set(None);
    }

    unsafe fn fit_font(&self, view: Viewport, caption: &str, area: RECT) -> Result<HFONT> {
        let mut metrics = NONCLIENTMETRICSW {
            cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        let query = SPI_GETNONCLIENTMETRICS.0;
        let data = Some((&raw mut metrics).cast());
        SystemParametersInfoForDpi(query, metrics.cbSize, data, 0, view.dpi)?;
        let mut face = metrics.lfMessageFont;
        // The system font may already be enlarged. Apply the preference once
        // to a 9 pt caption, keeping the user's system font as the floor.
        let original = face.lfHeight;
        let base = original.abs();
        let scaled = (12. * view.scale() * view.text_scale).round() as i32;
        let mut height = if view.text_scale > 1. { scaled } else { base };
        let pad = (8. * view.scale()).ceil() as i32;
        let width = area.right - area.left - pad;
        let room = area.bottom - area.top - pad;
        let text = HSTRING::from(if height > base { caption } else { "" });
        loop {
            face.lfHeight = if height > base { -height } else { original };
            let font = CreateFontIndirectW(&face);
            if font.is_invalid() {
                return Err(E_FAIL.into());
            }
            if height <= base {
                return Ok(font);
            }
            let dc = GetDC(Some(self.hwnd));
            if dc.is_invalid() {
                let _ = DeleteObject(font.into());
                return Err(E_FAIL.into());
            }
            let old = SelectObject(dc, font.into());
            let mut size = SIZE::default();
            let measured =
                !old.is_invalid() && GetTextExtentPoint32W(dc, &text, &mut size).as_bool();
            if !old.is_invalid() {
                SelectObject(dc, old);
            }
            ReleaseDC(Some(self.hwnd), dc);
            if measured && size.cx <= width && size.cy <= room {
                return Ok(font);
            }
            let _ = DeleteObject(font.into());
            let fit =
                (width as f32 / size.cx.max(1) as f32).min(room as f32 / size.cy.max(1) as f32);
            height = if measured {
                ((fit * height as f32) as i32).min(height - 1)
            } else {
                base
            };
        }
    }

    unsafe fn set_font(&self, font: HFONT) {
        let old = self.font.replace(font);
        let handle = WPARAM(font.0 as usize);
        SendMessageW(self.hwnd, WM_SETFONT, Some(handle), Some(LPARAM(1)));
        if !old.is_invalid() {
            let _ = DeleteObject(old.into());
        }
    }

    pub(super) unsafe fn fit(&self, view: Viewport, caption: &str, r: RECT) -> Result<()> {
        let size = |r: RECT| (r.right - r.left, r.bottom - r.top);
        let key = Some((view.dpi, view.text_scale));
        if self.typography.get() != key
            || (view.text_scale > 1. && size(self.area.get()) != size(r))
        {
            let font = self.fit_font(view, caption, r)?;
            self.typography.set(key);
            self.set_font(font);
        }
        if self.area.replace(r) != r {
            position(self.hwnd, r, SWP_SHOWWINDOW)?;
        }
        Ok(())
    }
}

impl<T> Drop for PushButton<T> {
    fn drop(&mut self) {
        unsafe {
            let font = self.font.get();
            if !font.is_invalid() {
                SendMessageW(self.hwnd, WM_SETFONT, None, None);
                let _ = DeleteObject(font.into());
            }
        }
    }
}

impl Window {
    pub(super) fn button(&self, hwnd: HWND) -> Option<Rc<PushButton>> {
        let children = self.children.borrow();
        children.buttons.iter().find(|b| b.hwnd == hwnd).cloned()
    }

    pub(super) unsafe fn command(&self, w: WPARAM, l: LPARAM) -> Result<()> {
        #[cfg(feature = "format-bar")]
        if let Some(tool) = self.tool(HWND(l.0 as _)) {
            return self.format_command(tool, w);
        }
        let Some(button) = self.button(HWND(l.0 as _)) else {
            return Ok(());
        };
        // These children all have ID zero. Only the sending HWND selects an action.
        if w.0 == BN_CLICKED as usize {
            self.post(Event::Press(button.id, self.revision.get()))?;
        } else if w.0 == (BN_SETFOCUS as usize) << 16 {
            self.last.set(button.hwnd);
            self.reveal()?;
        }
        Ok(())
    }

    pub(super) unsafe fn button_key(&self, msg: &MSG) -> Result<bool> {
        if msg.message != WM_KEYDOWN {
            return Ok(false);
        }
        let known = self.button(msg.hwnd).is_some();
        #[cfg(feature = "format-bar")]
        let known = known || self.tool(msg.hwnd).is_some();
        if !known {
            return Ok(false);
        }
        if GetFocus() != msg.hwnd {
            return Ok(true);
        }
        match VIRTUAL_KEY(msg.wParam.0 as u16) {
            #[cfg(feature = "format-bar")]
            VK_ESCAPE if self.tool(msg.hwnd).is_some() => self.return_to_field(),
            VK_TAB => self.tab(Some(msg.hwnd), GetKeyState(VK_SHIFT.0.into()) < 0)?,
            VK_RETURN => {
                if msg.lParam.0 & (1 << 30) == 0 {
                    SendMessageW(msg.hwnd, BM_CLICK, None, None);
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
