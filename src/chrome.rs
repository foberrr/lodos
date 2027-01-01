//! Windows'un başlık çubuğunu gizler. Pencere gerçek bir Windows penceresi olarak kalır:
//! kenarlardan boyutlandırma, yanlara yaslama ve çift tıkla büyütme çalışmaya devam eder.

/// Başlık şeridinin yüksekliği ve içindeki tıklanabilir alanlar, ekran ölçeğinden bağımsız birimle.
/// `ui/app.slint` içindeki `TitleBar` ile aynı olmalı.
pub const BAR: f32 = 48.0;
const LEFT: (f32, f32) = (118.0, 166.0);
const CENTER: f32 = 262.0;
const RIGHT: f32 = 204.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Main,
    Mini,
}

/// Mini oynatıcıda düğmelerin durduğu alan sürüklemeye kapalıdır.
const MINI_BUTTONS: (f32, f32) = (176.0, 44.0);
const MINI_TOP: (f32, f32) = (72.0, 32.0);

#[allow(dead_code)]
fn drags(kind: Kind, x: f32, y: f32, w: f32, h: f32) -> bool {
    match kind {
        Kind::Main => y < BAR && !(x >= LEFT.0 && x < LEFT.1) && (x - w / 2.0).abs() > CENTER && x < w - RIGHT,
        Kind::Mini => !(x > w - MINI_BUTTONS.0 && y > h - MINI_BUTTONS.1) && !(x > w - MINI_TOP.0 && y < MINI_TOP.1),
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::Gdi::ScreenToClient,
        UI::{
            HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::{
                GetClientRect, GetWindowLongW, IsZoomed, SetWindowPos, GWL_STYLE, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP,
                HTTOPLEFT, HTTOPRIGHT, NCCALCSIZE_PARAMS, SM_CXPADDEDBORDER, SM_CYSIZEFRAME, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
                WM_NCCALCSIZE, WM_NCHITTEST, WS_CAPTION,
            },
        },
    };

    fn framed(hwnd: HWND) -> bool {
        // Tam ekranda pencere başlıksız olur; o zaman hiçbir şeye dokunulmaz.
        unsafe { GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0 }
    }

    unsafe extern "system" fn hook(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, kind: usize) -> LRESULT {
        let kind = if kind == 0 { Kind::Main } else { Kind::Mini };
        unsafe {
            if msg == WM_NCCALCSIZE && wp.0 != 0 && kind == Kind::Main && framed(hwnd) {
                if IsZoomed(hwnd).as_bool() {
                    // Büyütülmüş pencere ekrandan taşar; taşan kenar geri alınır.
                    let dpi = GetDpiForWindow(hwnd);
                    let pad = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                    let r: &mut RECT = &mut (*(lp.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0];
                    r.left += pad;
                    r.right -= pad;
                    r.top += pad;
                    r.bottom -= pad;
                }
                return LRESULT(0);
            }
            if msg == WM_NCHITTEST && (kind == Kind::Mini || framed(hwnd)) {
                let mut p = POINT { x: (lp.0 & 0xFFFF) as u16 as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as u16 as i16 as i32 };
                let mut r = RECT::default();
                if ScreenToClient(hwnd, &mut p).as_bool() && GetClientRect(hwnd, &mut r).is_ok() {
                    let k = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
                    if kind == Kind::Main && !IsZoomed(hwnd).as_bool() {
                        let e = (6.0 * k) as i32;
                        let (l, t, rt, b) = (p.x < e, p.y < e, p.x >= r.right - e, p.y >= r.bottom - e);
                        let hit = match (l, t, rt, b) {
                            (true, true, ..) => HTTOPLEFT,
                            (_, true, true, _) => HTTOPRIGHT,
                            (true, _, _, true) => HTBOTTOMLEFT,
                            (_, _, true, true) => HTBOTTOMRIGHT,
                            (true, ..) => HTLEFT,
                            (_, true, ..) => HTTOP,
                            (_, _, true, _) => HTRIGHT,
                            (.., true) => HTBOTTOM,
                            _ => 0,
                        };
                        if hit != 0 {
                            return LRESULT(hit as isize);
                        }
                    }
                    let drag = drags(kind, p.x as f32 / k, p.y as f32 / k, r.right as f32 / k, r.bottom as f32 / k);
                    return LRESULT(if drag { HTCAPTION } else { HTCLIENT } as isize);
                }
            }
            DefSubclassProc(hwnd, msg, wp, lp)
        }
    }

    pub fn attach(window: &slint::Window, kind: Kind) -> Result<bool, String> {
        let handle = window.window_handle();
        let Ok(raw) = handle.window_handle().map(|h| h.as_raw()) else { return Ok(false) };
        let RawWindowHandle::Win32(h) = raw else { return Err("pencere türü tanınmadı".into()) };
        let hwnd = HWND(h.hwnd.get() as *mut _);
        unsafe {
            if !SetWindowSubclass(hwnd, Some(hook), 0x10D06, if kind == Kind::Main { 0 } else { 1 }).as_bool() {
                return Err("başlık çubuğu gizlenemedi".into());
            }
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
        Ok(true)
    }
}

#[cfg(windows)]
pub use win::attach;

#[cfg(not(windows))]
pub fn attach(_: &slint::Window, _: Kind) -> Result<bool, String> {
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_strip_drags_but_controls_do_not() {
        let d = |x, y| drags(Kind::Main, x, y, 1200.0, 760.0);
        assert!(d(40.0, 20.0) && d(250.0, 20.0) && d(950.0, 20.0));
        assert!(!d(140.0, 20.0) && !d(600.0, 20.0) && !d(1190.0, 20.0) && !d(1040.0, 20.0));
        assert!(!d(40.0, 60.0));
        let m = |x, y| drags(Kind::Mini, x, y, 380.0, 116.0);
        assert!(m(30.0, 50.0) && !m(330.0, 100.0) && !m(360.0, 10.0));
    }
}
