//! Everything that talks to Windows: putting windows behind the desktop icons, monitors, mouse.
use crate::scene::Rect;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub area: Rect,
    /// `area` without the taskbar
    pub work: Rect,
    pub primary: bool,
}

fn rect(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }
}

unsafe extern "system" fn add_monitor(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
    let mut i: MONITORINFO = std::mem::zeroed();
    i.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(m, &mut i) != 0 {
        (*(out as *mut Vec<Monitor>)).push(Monitor {
            area: rect(i.rcMonitor),
            work: rect(i.rcWork),
            primary: i.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
    }
    1
}

/// Primary first, then left to right.
pub fn monitors() -> Vec<Monitor> {
    let mut v: Vec<Monitor> = Vec::new();
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add_monitor), &mut v as *mut _ as LPARAM) };
    v.sort_by_key(|m| (!m.primary, m.area.x, m.area.y));
    v
}

unsafe fn find(parent: HWND, after: HWND, class: &str) -> HWND {
    FindWindowExW(parent, after, wide(class).as_ptr(), null())
}

/// (parent, sit right behind this window, which desktop layout it is)
unsafe fn find_slot() -> Option<(HWND, HWND, &'static str)> {
    let progman = find(null_mut(), null_mut(), "Progman");
    if progman.is_null() {
        return None;
    }
    // Ask explorer to split wallpaper and icons into two layers.
    let mut r = 0usize;
    SendMessageTimeoutW(progman, 0x052C, 0xD, 1, SMTO_NORMAL, 1000, &mut r);

    // Windows 11 24H2 and later: the icons live directly under Progman.
    let icons = find(progman, null_mut(), "SHELLDLL_DefView");
    if !icons.is_null() {
        return Some((progman, icons, "progman"));
    }
    // Before that: the icons are in one WorkerW, the wallpaper is the WorkerW behind it.
    let mut w = find(null_mut(), null_mut(), "WorkerW");
    while !w.is_null() {
        if !find(w, null_mut(), "SHELLDLL_DefView").is_null() {
            let back = find(null_mut(), w, "WorkerW");
            return (!back.is_null()).then_some((back, HWND_TOP, "workerw"));
        }
        w = find(null_mut(), w, "WorkerW");
    }
    None
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// One window behind the icons, covering one monitor.
pub struct Wall {
    hwnd: HWND,
    w: i32,
    h: i32,
    pub layout: &'static str,
}

impl Wall {
    pub fn attach(area: Rect) -> Option<Wall> {
        unsafe {
            let (parent, after, layout) = find_slot()?;
            let class = wide("MeowpaperWall");
            let inst = GetModuleHandleW(null());
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(wndproc);
            wc.hInstance = inst;
            wc.lpszClassName = class.as_ptr();
            RegisterClassW(&wc); // fails after the first time, which is fine

            let (w, h) = (area.w, area.h);
            let mut p = POINT { x: area.x, y: area.y };
            ScreenToClient(parent, &mut p);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                class.as_ptr(),
                class.as_ptr(),
                WS_CHILD,
                p.x, p.y, w, h,
                parent, null_mut(), inst, null(),
            );
            if hwnd.is_null() {
                return None;
            }
            SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
            SetWindowPos(hwnd, after, p.x, p.y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            Some(Wall { hwnd, w, h, layout })
        }
    }

    /// false once explorer restarted and took our window with it
    pub fn alive(&self) -> bool {
        unsafe { IsWindow(self.hwnd) != 0 }
    }

    pub fn present(&self, px: &[u32], (w, h): (usize, usize), to: Rect, smooth: bool, bg: u32) {
        assert!(px.len() >= w * h);
        unsafe {
            let dc = GetDC(self.hwnd);
            if dc.is_null() {
                return;
            }
            self.fill_around(dc, to, bg);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w as i32;
            bi.bmiHeader.biHeight = -(h as i32);
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB;
            SetStretchBltMode(dc, if smooth { HALFTONE } else { COLORONCOLOR });
            SetBrushOrgEx(dc, 0, 0, null_mut());
            StretchDIBits(
                dc,
                to.x, to.y, to.w, to.h,
                0, 0, w as i32, h as i32,
                px.as_ptr().cast(), &bi, DIB_RGB_COLORS, SRCCOPY,
            );
            ReleaseDC(self.hwnd, dc);
        }
    }

    unsafe fn fill_around(&self, dc: HDC, to: Rect, bg: u32) {
        let (r, b) = (to.x + to.w, to.y + to.h);
        if to.x <= 0 && to.y <= 0 && r >= self.w && b >= self.h {
            return;
        }
        // COLORREF is 0x00BBGGRR
        let brush = CreateSolidBrush((bg & 0xff) << 16 | (bg & 0xff00) | (bg >> 16 & 0xff));
        for (left, top, right, bottom) in [
            (0, 0, self.w, to.y),
            (0, b, self.w, self.h),
            (0, to.y, to.x, b),
            (r, to.y, self.w, b),
        ] {
            if right > left && bottom > top {
                FillRect(dc, &RECT { left, top, right, bottom }, brush);
            }
        }
        DeleteObject(brush);
    }
}

impl Drop for Wall {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.hwnd) };
    }
}

/// Ask Windows to draw the normal wallpaper again.
pub fn restore_wallpaper() {
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, null_mut(), SPIF_SENDCHANGE) };
}

pub fn pump_messages() {
    unsafe {
        let mut m: MSG = std::mem::zeroed();
        while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

unsafe fn is_desktop(h: HWND) -> bool {
    let mut buf = [0u16; 32];
    let n = GetClassNameW(h, buf.as_mut_ptr(), 32).max(0) as usize;
    matches!(String::from_utf16_lossy(&buf[..n]).as_str(), "Progman" | "WorkerW")
}

unsafe extern "system" fn add_window(h: HWND, out: LPARAM) -> BOOL {
    let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
    // Layered and click-through windows are usually overlays you can see through.
    let see_through = ex & (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW) != 0;
    if IsWindowVisible(h) == 0 || IsIconic(h) != 0 || see_through || is_desktop(h) {
        return 1;
    }
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&mut cloaked as *mut u32).cast(), 4);
    let mut r: RECT = std::mem::zeroed();
    if cloaked == 0 && GetWindowRect(h, &mut r) != 0 {
        (*(out as *mut Vec<Rect>)).push(rect(r));
    }
    1
}

/// Rectangles of every ordinary window on screen.
pub fn windows() -> Vec<Rect> {
    let mut v: Vec<Rect> = Vec::new();
    unsafe { EnumWindows(Some(add_window), &mut v as *mut _ as LPARAM) };
    v
}

/// Is some window hiding this whole monitor (taskbar aside)?
pub fn covered(m: &Monitor, windows: &[Rect]) -> bool {
    let a = m.work;
    windows
        .iter()
        .any(|r| r.x <= a.x && r.y <= a.y && r.x + r.w >= a.x + a.w && r.y + r.h >= a.y + a.h)
}

/// -1..1 on this monitor, clamped when the pointer is on another one
pub fn mouse(area: Rect) -> (f32, f32) {
    let mut p = POINT { x: area.x + area.w / 2, y: area.y + area.h / 2 };
    unsafe { GetCursorPos(&mut p) };
    let f = |v: i32, s: i32| (v as f32 / (s as f32 / 2.0) - 1.0).clamp(-1.0, 1.0);
    (f(p.x - area.x, area.w), f(p.y - area.y, area.h))
}

/// Left button held on the desktop itself, on this monitor.
pub fn pressing_desktop(area: Rect) -> bool {
    unsafe {
        if GetAsyncKeyState(VK_LBUTTON as i32) >= 0 {
            return false;
        }
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p) != 0
            && (area.x..area.x + area.w).contains(&p.x)
            && (area.y..area.y + area.h).contains(&p.y)
            && is_desktop(GetAncestor(WindowFromPoint(p), GA_ROOT))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covering_is_per_monitor() {
        let mon = |x| {
            let area = Rect { x, y: 0, w: 1920, h: 1080 };
            Monitor { area, work: Rect { h: 1032, ..area }, primary: x == 0 }
        };
        let (left, right) = (mon(-1920), mon(0));
        let maximised = [Rect { x: -8, y: -8, w: 1936, h: 1048 }];
        assert!(covered(&right, &maximised) && !covered(&left, &maximised));
        let half = [Rect { x: 0, y: 0, w: 960, h: 1032 }, Rect { x: 960, y: 0, w: 960, h: 1032 }];
        assert!(!covered(&right, &half));
        assert!(covered(&left, &[Rect { x: -1920, y: 0, w: 3840, h: 1080 }]));
    }
}
