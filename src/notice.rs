//! A plain page of text, shown in place of a wallpaper that does not work.
use crate::desktop::wide;
use crate::scene::{Input, Rect, Scene, Tick};
use std::ptr::null_mut;
use std::time::Duration;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::*;

const PAPER: u32 = 0x0d1020;
/// COLORREF is 0x00BBGGRR
const INK: u32 = 0x00f0e6dc;

pub struct Notice {
    text: String,
    size: (i32, i32),
}

impl Notice {
    pub fn new(text: String, size: (i32, i32)) -> Notice {
        Notice { text, size: (size.0.max(1), size.1.max(1)) }
    }

    fn write(&self, out: &mut [u32]) {
        let (w, h) = self.size;
        let n = w as usize * h as usize;
        out[..n].fill(PAPER);
        unsafe {
            let mut about: BITMAPINFO = std::mem::zeroed();
            about.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            about.bmiHeader.biWidth = w;
            about.bmiHeader.biHeight = -h;
            about.bmiHeader.biPlanes = 1;
            about.bmiHeader.biBitCount = 32;
            about.bmiHeader.biCompression = BI_RGB;
            let dc = CreateCompatibleDC(null_mut());
            let mut bits = null_mut();
            let page = CreateDIBSection(dc, &about, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if !page.is_null() {
                let px = std::slice::from_raw_parts_mut(bits.cast::<u32>(), n);
                px.copy_from_slice(&out[..n]);
                let font = CreateFontW(
                    -(h / 45).max(14), 0, 0, 0, 400, 0, 0, 0,
                    DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0,
                    wide("Consolas").as_ptr(),
                );
                let (old_page, old_font) = (SelectObject(dc, page), SelectObject(dc, font));
                SetTextColor(dc, INK);
                SetBkMode(dc, TRANSPARENT as i32);
                // Further in than the usual columns of desktop icons.
                let mut area = RECT { left: w / 4, top: h / 5, right: w - w / 12, bottom: h - h / 8 };
                let text = wide(&self.text);
                DrawTextW(dc, text.as_ptr(), -1, &mut area, DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL);
                GdiFlush();
                out[..n].copy_from_slice(px);
                SelectObject(dc, old_font);
                SelectObject(dc, old_page);
                DeleteObject(font);
                DeleteObject(page);
            }
            DeleteDC(dc);
        }
    }
}

impl Scene for Notice {
    fn size(&self) -> (usize, usize) {
        (self.size.0 as usize, self.size.1 as usize)
    }
    fn dest(&self) -> Rect {
        Rect { x: 0, y: 0, w: self.size.0, h: self.size.1 }
    }
    fn frame(&mut self, _: &Input, out: &mut [u32]) -> Tick {
        self.write(out);
        Tick { changed: true, wait: Duration::from_secs(3600) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_something() {
        let input = Input { ms: 0.0, mouse: (0.0, 0.0), clicked: false, late: Duration::ZERO };
        let count = |text: &str| {
            let mut n = Notice::new(text.into(), (640, 360));
            let mut px = vec![0; 640 * 360];
            assert!(n.frame(&input, &mut px).changed);
            px.iter().filter(|p| **p & 0xffffff != PAPER).count()
        };
        assert_eq!(count(""), 0);
        let (short, long) = (count("line 3"), count("line 3: undeclared identifier 'colour'\n貓"));
        assert!(short > 20 && long > short * 3, "{short} {long}");
    }
}
