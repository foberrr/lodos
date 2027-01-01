//! Saatin yanındaki simge: pencere kapatılınca Lodos arkada çalmaya devam eder.
#[allow(dead_code)]
pub const SHOW: u32 = 1;
pub const TOGGLE: u32 = 2;
pub const NEXT: u32 = 3;
pub const PREV: u32 = 4;
pub const QUIT: u32 = 5;

#[cfg(windows)]
mod win {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::cell::RefCell;
    use windows::{
        core::{w, PCWSTR},
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
            UI::{
                Shell::{DefSubclassProc, SetWindowSubclass, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW},
                WindowsAndMessaging::{
                    AppendMenuW, CreateIcon, CreatePopupMenu, DestroyMenu, GetCursorPos, IsIconic, RegisterWindowMessageW, SetForegroundWindow, ShowWindow, TrackPopupMenu, HICON,
                    MF_SEPARATOR, MF_STRING, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_LBUTTONUP, WM_RBUTTONUP,
                },
            },
        },
    };

    const MSG: u32 = WM_APP + 77;

    struct Tray {
        hwnd: HWND,
        icon: HICON,
        again: u32,
        tip: String,
        click: fn(u32),
    }
    thread_local!(static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) });

    impl Tray {
        fn data(&self) -> NOTIFYICONDATAW {
            let mut d = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: self.hwnd,
                uID: 1,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: MSG,
                hIcon: self.icon,
                ..Default::default()
            };
            for (a, b) in d.szTip.iter_mut().zip(self.tip.encode_utf16().take(120)) {
                *a = b;
            }
            d
        }
    }

    unsafe extern "system" fn hook(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
        let (click, again) = TRAY.with(|t| t.try_borrow().ok().and_then(|t| t.as_ref().map(|t| (t.click, t.again)))).map_or((None, 0), |(c, a)| (Some(c), a));
        unsafe {
            if msg == MSG {
                if let Some(click) = click {
                    match (lp.0 & 0xFFFF) as u32 {
                        WM_LBUTTONUP => click(SHOW),
                        WM_RBUTTONUP => {
                            if let Ok(m) = CreatePopupMenu() {
                                let rows: [(u32, PCWSTR); 5] = [(SHOW, w!("Lodos'u aç")), (TOGGLE, w!("Çal / duraklat")), (NEXT, w!("Sonraki")), (PREV, w!("Önceki")), (QUIT, w!("Çıkış"))];
                                for (id, text) in rows {
                                    if id == TOGGLE || id == QUIT {
                                        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
                                    }
                                    let _ = AppendMenuW(m, MF_STRING, id as usize, text);
                                }
                                let mut p = POINT::default();
                                let _ = GetCursorPos(&mut p);
                                // Öne alınmazsa menü dışarı tıklayınca kapanmıyor
                                let _ = SetForegroundWindow(hwnd);
                                let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, None, hwnd, None);
                                let _ = DestroyMenu(m);
                                if id.0 > 0 {
                                    click(id.0 as u32);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                return LRESULT(0);
            }
            if again != 0 && msg == again {
                // Explorer yeniden başladı; simge tekrar eklenir
                TRAY.with(|t| {
                    if let Some(t) = t.try_borrow().ok().as_ref().and_then(|t| t.as_ref()) {
                        let _ = Shell_NotifyIconW(NIM_ADD, &t.data());
                    }
                });
            }
            DefSubclassProc(hwnd, msg, wp, lp)
        }
    }

    pub fn attach(window: &slint::Window, click: fn(u32)) -> Result<bool, String> {
        let handle = window.window_handle();
        let Ok(raw) = handle.window_handle().map(|h| h.as_raw()) else { return Ok(false) };
        let RawWindowHandle::Win32(h) = raw else { return Err("pencere türü tanınmadı".into()) };
        let hwnd = HWND(h.hwnd.get() as *mut _);
        let img = image::load_from_memory(include_bytes!("../ui/icons/lodos.png")).map_err(|e| e.to_string())?.resize_exact(32, 32, image::imageops::FilterType::Triangle).to_rgba8();
        let bgra: Vec<u8> = img.pixels().flat_map(|p| [p.0[2], p.0[1], p.0[0], p.0[3]]).collect();
        unsafe {
            let icon = CreateIcon(None, 32, 32, 1, 32, [0u8; 128].as_ptr(), bgra.as_ptr()).map_err(|e| e.to_string())?;
            let t = Tray { hwnd, icon, again: RegisterWindowMessageW(w!("TaskbarCreated")), tip: "Lodos".into(), click };
            if !Shell_NotifyIconW(NIM_ADD, &t.data()).as_bool() {
                return Err("simge eklenemedi".into());
            }
            TRAY.with(|c| *c.borrow_mut() = Some(t));
            if !SetWindowSubclass(hwnd, Some(hook), 0x10D07, 0).as_bool() {
                remove();
                return Err("simge tıklamaları dinlenemedi".into());
            }
        }
        Ok(true)
    }

    fn with<R>(f: impl FnOnce(&mut Tray) -> R) -> Option<R> {
        TRAY.with(|t| t.try_borrow_mut().ok().and_then(|mut t| t.as_mut().map(f)))
    }

    pub fn tip(text: &str) {
        with(|t| {
            if t.tip != text {
                t.tip = text.into();
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_MODIFY, &t.data());
                }
            }
        });
    }

    pub fn remove() {
        with(|t| unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &t.data());
        });
        TRAY.with(|t| *t.borrow_mut() = None);
    }

    /// Pencereyi gizler. Simge yoksa `false`: o zaman gizlemek pencereyi kaybettirir.
    pub fn hide() -> bool {
        let Some(h) = with(|t| t.hwnd) else { return false };
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
        true
    }

    pub fn show() {
        let Some(h) = with(|t| t.hwnd) else { return };
        unsafe {
            let _ = ShowWindow(h, if IsIconic(h).as_bool() { SW_RESTORE } else { SW_SHOW });
            let _ = SetForegroundWindow(h);
        }
    }
}

#[cfg(windows)]
pub use win::{attach, hide, remove, show, tip};

#[cfg(not(windows))]
mod other {
    pub fn attach(_: &slint::Window, _: fn(u32)) -> Result<bool, String> {
        Ok(true)
    }
    pub fn tip(_: &str) {}
    pub fn remove() {}
    pub fn hide() -> bool {
        false
    }
    pub fn show() {}
}
#[cfg(not(windows))]
pub use other::*;
