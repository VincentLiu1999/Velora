//! One non-visible top-level window receives shell notifications on the UI thread.
use super::{Command, Item};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::rc::{Rc, Weak};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::{Shell::*, WindowsAndMessaging::*};
use windows_sys::core::w;

const CLASS: *const u16 = w!("Velora.Tray");
const CALLBACK: u32 = WM_APP + 1;
const ID: u32 = 1;
const KEY_SELECT: u32 = NIN_SELECT | 1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Event {
    Open,
    Menu(i32, i32),
    TaskbarCreated,
}

thread_local! {
    static ACTIVE: RefCell<Weak<Tray>> = const { RefCell::new(Weak::new()) };
}

type Handler = dyn Fn(&Tray, Event);

pub(super) struct Tray {
    hwnd: HWND,
    icon: HICON,
    restart: u32,
    handle: Box<Handler>,
}

fn decode(w: WPARAM, l: LPARAM) -> Option<Event> {
    // Version 4 packs the icon ID and event in lParam, signed screen coordinates in wParam.
    if (l as u32 >> 16) != ID {
        return None;
    }
    match l as u32 & 0xffff {
        NIN_SELECT | KEY_SELECT => Some(Event::Open),
        WM_CONTEXTMENU => Some(Event::Menu(w as i16 as i32, (w >> 16) as i16 as i32)),
        _ => None,
    }
}

unsafe extern "system" fn receive(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_CLOSE {
        // This helper must outlive the visible window. Only its owner destroys it.
        return 0;
    }
    let event = if msg == CALLBACK {
        decode(w, l)
    } else if msg >= 0xc000
        && ACTIVE.with_borrow(|slot| {
            slot.upgrade()
                .is_some_and(|tray| tray.hwnd == hwnd && tray.restart == msg)
        })
    {
        Some(Event::TaskbarCreated)
    } else {
        None
    };
    if let Some(event) = event {
        // Never call the UI from inside the window procedure or the menu's nested loop.
        let source = hwnd as usize;
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(tray) = ACTIVE.with_borrow(Weak::upgrade)
                && tray.hwnd as usize == source
            {
                (tray.handle)(&tray, event);
            }
        });
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

fn make_icon(image: &slint::Image) -> Option<HICON> {
    let pixels = image.to_rgba8_premultiplied()?;
    let (width, height) = (pixels.width(), pixels.height());
    if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
        return None;
    }
    let mut bgra = pixels.as_bytes().to_vec();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    // A monochrome bitmap uses word-aligned scan lines. CreateIconIndirect copies both bitmaps.
    let mask = vec![0u16; (width.div_ceil(16) * height) as usize];
    unsafe {
        let color = CreateBitmap(width as i32, height as i32, 1, 32, bgra.as_ptr().cast());
        if color.is_null() {
            return None;
        }
        let mono = CreateBitmap(width as i32, height as i32, 1, 1, mask.as_ptr().cast());
        if mono.is_null() {
            DeleteObject(color);
            return None;
        }
        let icon = CreateIconIndirect(&ICONINFO {
            fIcon: 1,
            hbmColor: color,
            hbmMask: mono,
            ..Default::default()
        });
        DeleteObject(mono);
        DeleteObject(color);
        (!icon.is_null()).then_some(icon)
    }
}

impl Tray {
    pub(super) fn new(
        image: &slint::Image,
        handle: impl Fn(&Tray, Event) + 'static,
    ) -> Option<Rc<Self>> {
        let restart = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        if restart == 0 {
            return None;
        }
        let icon = make_icon(image)?;
        // A message-only HWND would miss the Explorer restart broadcast.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(null());
            let class = WNDCLASSW {
                hInstance: instance,
                lpfnWndProc: Some(receive),
                lpszClassName: CLASS,
                ..Default::default()
            };
            if instance.is_null() || RegisterClassW(&class) == 0 {
                DestroyIcon(icon);
                return None;
            }
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if hwnd.is_null() {
                UnregisterClassW(CLASS, instance);
                DestroyIcon(icon);
                return None;
            }
            hwnd
        };
        let tray = Rc::new(Self {
            hwnd,
            icon,
            restart,
            handle: Box::new(handle),
        });
        ACTIVE.set(Rc::downgrade(&tray));
        Some(tray)
    }

    fn notify(&self, message: NOTIFY_ICON_MESSAGE) -> bool {
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: ID,
            uCallbackMessage: CALLBACK,
            uFlags: NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP | NIF_ICON,
            hIcon: self.icon,
            Anonymous: NOTIFYICONDATAW_0 {
                uVersion: NOTIFYICON_VERSION_4,
            },
            ..Default::default()
        };
        for (dest, src) in data.szTip.iter_mut().zip("Velora".encode_utf16()) {
            *dest = src;
        }
        unsafe { Shell_NotifyIconW(message, &data) != 0 }
    }

    pub(super) fn ensure(&self) -> bool {
        if !self.notify(NIM_MODIFY) && !self.notify(NIM_ADD) {
            return false;
        }
        if !self.notify(NIM_SETVERSION) {
            self.notify(NIM_DELETE);
            return false;
        }
        true
    }

    pub(super) fn popup(&self, items: &[Item], x: i32, y: i32) -> Option<Command> {
        let menu = Menu::new()?;
        for (index, item) in items.iter().enumerate() {
            let flags = if item.label.is_empty() {
                MF_SEPARATOR
            } else if item.action.is_none() {
                MF_GRAYED
            } else {
                MF_STRING
            };
            let text: Vec<u16> = item.label.encode_utf16().chain([0]).collect();
            if unsafe { AppendMenuW(menu.0, flags, index + 1, text.as_ptr()) } == 0 {
                return None;
            }
        }
        // TPM_RETURNCMD returns the selected ID rather than posting WM_COMMAND.
        let id = unsafe {
            SetMenuDefaultItem(menu.0, 1, 0);
            SetForegroundWindow(self.hwnd);
            let id = TrackPopupMenu(
                menu.0,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
                x,
                y,
                0,
                self.hwnd,
                null(),
            );
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            id as usize
        };
        if id == 0 {
            self.notify(NIM_SETFOCUS);
            return None;
        }
        items.get(id - 1)?.action
    }
}

struct Menu(HMENU);

impl Menu {
    fn new() -> Option<Self> {
        let handle = unsafe { CreatePopupMenu() };
        if handle.is_null() {
            None
        } else {
            Some(Self(handle))
        }
    }
}

impl Drop for Menu {
    fn drop(&mut self) {
        unsafe {
            DestroyMenu(self.0);
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        ACTIVE.set(Weak::new());
        self.notify(NIM_DELETE);
        unsafe {
            DestroyWindow(self.hwnd);
            DestroyIcon(self.icon);
            UnregisterClassW(CLASS, GetModuleHandleW(null()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_four_events_handle_keyboard_and_negative_monitor_coordinates() {
        let event = |message| ((ID << 16) | message) as isize;
        assert_eq!(decode(0, event(NIN_SELECT)), Some(Event::Open));
        assert_eq!(decode(0, event(KEY_SELECT)), Some(Event::Open));
        assert_eq!(
            decode(0xffec_fff6, event(WM_CONTEXTMENU)),
            Some(Event::Menu(-10, -20))
        );
        assert_eq!(decode(0, WM_CONTEXTMENU as isize), None);
        assert_eq!(decode(0, event(WM_MOUSEMOVE)), None);
    }
}
