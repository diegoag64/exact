use crate::Held;
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::WM_SYSKEYDOWN};

/// The character that a key types now, as `KeyboardEvent.key` has it. None for a key with a
/// name, for one held with Control, Alt or the Windows key, and for an accent that waits for its
/// letter.
#[cfg(feature = "tray")]
pub fn typed(message: u32, key: u16, held: Held) -> Option<char> {
    if message == WM_SYSKEYDOWN || !held.types() {
        return None;
    }
    let capital = unsafe { GetKeyState(VK_CAPITAL.into()) } & 1 != 0;
    let mut units = [0; 2];
    let count = usize::try_from(translate(key, held, capital, &mut units)).ok()?;
    let mut typed = char::decode_utf16(units.get(..count)?.iter().copied());
    let (Some(Ok(typed)), None) = (typed.next(), typed.next()) else {
        return None;
    };
    (!typed.is_control() && typed != ' ').then_some(typed)
}

/// How many UTF-16 units the key types.
#[cfg(feature = "tray")]
fn translate(key: u16, held: Held, capital: bool, units: &mut [u16; 2]) -> i32 {
    let mut keyboard = [0; 256];
    keyboard[usize::from(VK_SHIFT)] = if held.shift { 0x80 } else { 0 };
    keyboard[usize::from(VK_CAPITAL)] = capital.into();
    // The last argument keeps an accent that waits for its letter.
    unsafe { ToUnicode(key.into(), 0, keyboard.as_ptr(), units.as_mut_ptr(), 2, 4) }
}

pub fn name(message: u32, key: u16, held: Held) -> Option<&'static str> {
    let navigation = held.alt && matches!(key, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN);
    Some(match key {
        _ if message == WM_SYSKEYDOWN && !navigation => return None,
        #[cfg(feature = "range-text")]
        VK_F2 => "F2",
        VK_F3 => "F3",
        VK_F4 => "F4",
        VK_F5 => "F5",
        // F10 is a system key, which opens the menu bar.
        #[cfg(feature = "tray")]
        VK_F1..=VK_F12 => {
            const NAMES: [&str; 12] = [
                "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
            ];
            NAMES[usize::from(key - VK_F1)]
        }
        VK_A..=VK_Z if held.control && !held.alt => {
            let index = usize::from(key - VK_A);
            &"abcdefghijklmnopqrstuvwxyz"[index..index + 1]
        }
        VK_0..=VK_9 | VK_NUMPAD0..=VK_NUMPAD9 if held == Held::default() => {
            let code = u32::from(key);
            if key <= VK_9 && unsafe { MapVirtualKeyW(code, MAPVK_VK_TO_CHAR) } != code {
                return None;
            }
            let base = if key <= VK_9 { VK_0 } else { VK_NUMPAD0 };
            let index = usize::from(key - base);
            &"0123456789"[index..index + 1]
        }
        VK_LEFT => "ArrowLeft",
        VK_RIGHT => "ArrowRight",
        VK_UP => "ArrowUp",
        VK_DOWN => "ArrowDown",
        VK_TAB => "Tab",
        VK_RETURN => "Enter",
        VK_DELETE => "Delete",
        #[cfg(feature = "tray")]
        VK_BACK => "Backspace",
        #[cfg(feature = "tray")]
        VK_INSERT => "Insert",
        VK_ESCAPE => "Escape",
        VK_SPACE => " ",
        VK_HOME => "Home",
        VK_END => "End",
        VK_NEXT => "PageDown",
        VK_PRIOR => "PageUp",
        VK_BROWSER_BACK => "BrowserBack",
        VK_BROWSER_FORWARD => "BrowserForward",
        #[cfg(feature = "tray")]
        _ if !held.alt => {
            use display::host::bar::TYPED;
            let mut typed = [0; 2];
            let count = translate(key, held, false, &mut typed);
            let typed = char::from_u32(typed[0].into()).filter(|_| count == 1)?;
            let at = TYPED.find(typed.to_ascii_lowercase())?;
            &TYPED[at..at + 1]
        }
        _ => return None,
    })
}
