//! Windows görev çubuğundaki önizlemenin altına oynatma düğmeleri koyar.
pub const LIKE: u32 = 1;
pub const PREV: u32 = 2;
pub const TOGGLE: u32 = 3;
pub const NEXT: u32 = 4;

#[derive(Clone, Copy, PartialEq, Default)]
pub struct State {
    pub song: bool,
    pub playing: bool,
    pub liked: bool,
}

#[cfg(windows)]
mod win {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::cell::RefCell;
    use windows::{
        core::w,
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, WPARAM},
            System::{
                Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
                Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD},
            },
            UI::{
                Shell::{
                    DefSubclassProc, ITaskbarList3, SetWindowSubclass, TaskbarList, THBF_DISABLED, THBF_ENABLED, THBN_CLICKED, THB_FLAGS, THB_ICON, THB_TOOLTIP,
                    THUMBBUTTON,
                },
                WindowsAndMessaging::{CreateIcon, RegisterWindowMessageW, HICON, WM_COMMAND},
            },
        },
    };

    struct Bar {
        hwnd: HWND,
        list: ITaskbarList3,
        /// prev, play, pause, next, boş kalp, dolu kalp
        icons: [HICON; 6],
        created: u32,
        added: bool,
        tries: u32,
        state: State,
        click: fn(u32),
    }

    thread_local!(static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) });

    /// Görev çubuğu açık renkse simgeler koyu çizilir.
    fn light_taskbar() -> bool {
        let (mut v, mut n) = (0u32, 4u32);
        let ok = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
                w!("SystemUsesLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some(&mut v as *mut u32 as *mut _),
                Some(&mut n),
            )
        };
        ok.is_ok() && v == 1
    }

    fn icon(png: &[u8], dark: bool) -> Option<HICON> {
        let img = image::load_from_memory(png).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        let c = if dark { 30 } else { 255 };
        let bgra: Vec<u8> = img.pixels().flat_map(|p| [c, c, c, p.0[3]]).collect();
        // Saydamlık 32 bit renkte; eski tip maske boş bırakılır.
        let mask = vec![0u8; (w.div_ceil(16) * 2 * h) as usize];
        unsafe { CreateIcon(None, w as i32, h as i32, 1, 32, mask.as_ptr(), bgra.as_ptr()) }.ok()
    }

    impl Bar {
        fn buttons(&self) -> [THUMBBUTTON; 4] {
            let s = self.state;
            let make = |id, icon: usize, tip: &str| {
                let mut b = THUMBBUTTON {
                    dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                    iId: id,
                    hIcon: self.icons[icon],
                    dwFlags: if s.song { THBF_ENABLED } else { THBF_DISABLED },
                    ..Default::default()
                };
                for (d, c) in b.szTip.iter_mut().zip(tip.encode_utf16().take(259)) {
                    *d = c;
                }
                b
            };
            [
                make(LIKE, if s.liked { 5 } else { 4 }, if s.liked { "Beğenmekten vazgeç" } else { "Beğen" }),
                make(PREV, 0, "Önceki"),
                make(TOGGLE, if s.playing { 2 } else { 1 }, if s.playing { "Duraklat" } else { "Çal" }),
                make(NEXT, 3, "Sonraki"),
            ]
        }

        fn push(&mut self) {
            let b = self.buttons();
            unsafe {
                if self.added {
                    let _ = self.list.ThumbBarUpdateButtons(self.hwnd, &b);
                } else {
                    let r = self.list.ThumbBarAddButtons(self.hwnd, &b);
                    self.added = r.is_ok();
                    self.tries += 1;
                    match r {
                        Ok(()) => crate::config::note("görev çubuğu: düğmeler eklendi"),
                        Err(e) if self.tries == 6 => crate::config::note(&format!("görev çubuğu: düğmeler eklenemedi, {e}")),
                        Err(_) => {}
                    }
                }
            }
        }
    }

    unsafe extern "system" fn hook(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
        if msg == WM_COMMAND && (wp.0 >> 16) as u32 & 0xFFFF == THBN_CLICKED {
            let click = BAR.with(|b| b.try_borrow().ok().and_then(|b| b.as_ref().map(|b| b.click)));
            if let Some(click) = click {
                click((wp.0 & 0xFFFF) as u32);
                return LRESULT(0);
            }
        }
        BAR.with(|b| {
            if let Ok(mut b) = b.try_borrow_mut() {
                // Görev çubuğu düğmesi yeni oluştu (ya da Explorer yeniden başladı)
                if let Some(b) = b.as_mut().filter(|b| b.created != 0 && b.created == msg) {
                    b.added = false;
                    b.push();
                }
            }
        });
        unsafe { DefSubclassProc(hwnd, msg, wp, lp) }
    }

    /// `Ok(false)`: pencere henüz oluşmadı, biraz sonra yeniden denenmeli.
    pub fn attach(window: &slint::Window, click: fn(u32)) -> Result<bool, String> {
        let handle = window.window_handle();
        let Ok(raw) = handle.window_handle().map(|h| h.as_raw()) else { return Ok(false) };
        let RawWindowHandle::Win32(h) = raw else { return Err("pencere türü tanınmadı".into()) };
        let hwnd = HWND(h.hwnd.get() as *mut _);
        let dark = light_taskbar();
        let ic = |b: &[u8]| icon(b, dark).ok_or("simge oluşturulamadı");
        let icons = [
            ic(include_bytes!("../ui/icons/bar/prev.png"))?,
            ic(include_bytes!("../ui/icons/bar/play.png"))?,
            ic(include_bytes!("../ui/icons/bar/pause.png"))?,
            ic(include_bytes!("../ui/icons/bar/next.png"))?,
            ic(include_bytes!("../ui/icons/bar/heart.png"))?,
            ic(include_bytes!("../ui/icons/bar/heartf.png"))?,
        ];
        unsafe {
            // Zaten açıksa zararsız bir uyarı döner
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER).map_err(|e| format!("ITaskbarList3: {e}"))?;
            list.HrInit().map_err(|e| format!("HrInit: {e}"))?;
            let created = RegisterWindowMessageW(w!("TaskbarButtonCreated"));
            BAR.with(|b| *b.borrow_mut() = Some(Bar { hwnd, list, icons, created, added: false, tries: 0, state: State::default(), click }));
            if !SetWindowSubclass(hwnd, Some(hook), 0x10D05, 0).as_bool() {
                return Err("pencere mesajları dinlenemedi".into());
            }
        }
        Ok(true)
    }

    /// Düğmeleri duruma göre yeniler. Henüz eklenememişse yeniden dener.
    pub fn update(s: State) {
        BAR.with(|b| {
            if let Ok(mut b) = b.try_borrow_mut() {
                if let Some(b) = b.as_mut().filter(|b| b.state != s || !b.added) {
                    b.state = s;
                    b.push();
                }
            }
        });
    }
}

#[cfg(windows)]
pub use win::{attach, update};

#[cfg(not(windows))]
pub fn attach(_: &slint::Window, _: fn(u32)) -> Result<bool, String> {
    Ok(true)
}
#[cfg(not(windows))]
pub fn update(_: State) {}
