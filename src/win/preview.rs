//! Cursor previews drawn by Windows itself (`LoadImageW` + `DrawIconEx`).

use super::wide;
use crate::ani;
use std::io;
use std::path::Path;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLACKNESS, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GdiFlush, HBITMAP, HDC, PatBlt, SelectObject, WHITENESS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DI_NORMAL, DestroyCursor, DrawIconEx, HCURSOR, IMAGE_CURSOR, LR_LOADFROMFILE, LoadCursorFromFileW, LoadImageW,
};

/// One RGBA frame (not premultiplied).
pub struct Frame {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Cuts all frames to the smallest rectangle that holds every visible pixel
/// of any frame, so the cursor can be centred without jumping between frames.
pub fn crop_to_content(frames: &mut [Frame]) {
    let Some(first) = frames.first() else { return };
    let (w, h) = (first.width as usize, first.height as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for f in frames.iter() {
        for y in 0..h {
            for x in 0..w {
                if f.rgba[(y * w + x) * 4 + 3] != 0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x + 1);
                    y1 = y1.max(y + 1);
                }
            }
        }
    }
    if x0 >= x1 || y0 >= y1 {
        return; // fully transparent: keep as is
    }
    for f in frames.iter_mut() {
        let mut out = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
        for y in y0..y1 {
            out.extend_from_slice(&f.rgba[(y * w + x0) * 4..(y * w + x1) * 4]);
        }
        f.rgba = out;
        f.width = (x1 - x0) as u32;
        f.height = (y1 - y0) as u32;
    }
}

pub struct Preview {
    pub frames: Vec<Frame>,
    /// Display time of each frame in milliseconds (one entry per frame).
    pub delays_ms: Vec<u32>,
}

struct Cursor(HCURSOR);

impl Drop for Cursor {
    fn drop(&mut self) {
        unsafe { DestroyCursor(self.0) };
    }
}

fn load(path: &Path, size: u32) -> io::Result<Cursor> {
    let path_w = wide(path);
    let size = size as i32;
    let mut handle = unsafe {
        LoadImageW(
            std::ptr::null_mut(),
            path_w.as_ptr(),
            IMAGE_CURSOR,
            size,
            size,
            LR_LOADFROMFILE,
        )
    };
    if handle.is_null() {
        // Documented loader for both .cur and .ani at the default size.
        handle = unsafe { LoadCursorFromFileW(path_w.as_ptr()) };
    }
    if handle.is_null() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Windows cannot load this file as a cursor.",
        ));
    }
    Ok(Cursor(handle))
}

/// True when Windows can load the file as a cursor.
pub fn is_valid_cursor(path: &Path) -> bool {
    load(path, 32).is_ok()
}

/// Steps of an animated cursor and their timing; a static cursor has one step.
fn timing(path: &Path) -> Vec<u32> {
    std::fs::read(path)
        .ok()
        .and_then(|data| ani::timing(&data))
        .map(|t| t.step_ms)
        .unwrap_or_else(|| vec![0])
}

/// Memory DC with a 32-bit top-down DIB section selected into it.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: *mut core::ffi::c_void,
    bits: *mut u8,
    size: u32,
}

impl Canvas {
    fn new(size: u32) -> io::Result<Canvas> {
        unsafe {
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return Err(io::Error::last_os_error());
            }
            let old = SelectObject(dc, bitmap);
            Ok(Canvas {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                size,
            })
        }
    }

    /// Draws one step on a black or white background and returns BGRA pixels.
    fn draw(&self, cursor: &Cursor, step: u32, white: bool) -> io::Result<Vec<u8>> {
        let s = self.size as i32;
        unsafe {
            PatBlt(self.dc, 0, 0, s, s, if white { WHITENESS } else { BLACKNESS });
            if DrawIconEx(self.dc, 0, 0, cursor.0, s, s, step, std::ptr::null_mut(), DI_NORMAL) == 0 {
                return Err(io::Error::last_os_error());
            }
            GdiFlush();
            let len = (self.size * self.size * 4) as usize;
            Ok(std::slice::from_raw_parts(self.bits, len).to_vec())
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// Recovers colour and transparency from the same image drawn on black and
/// on white. Works for every cursor format, including ones without an alpha
/// channel. Cursors that invert the screen are shown as a dark outline.
fn unblend(on_black: &[u8], on_white: &[u8]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(on_black.len());
    for (b, w) in on_black.as_chunks::<4>().0.iter().zip(on_white.as_chunks::<4>().0) {
        // Channels are B, G, R. Per channel: white - black = 255 - alpha.
        let diff = (0..3).map(|i| w[i] as i32 - b[i] as i32).sum::<i32>() / 3;
        let alpha = (255 - diff).clamp(0, 255);
        if alpha == 0 {
            rgba.extend([0, 0, 0, 0]);
            continue;
        }
        let un = |c: u8| ((c as i32 * 255 + alpha / 2) / alpha).clamp(0, 255) as u8;
        rgba.extend([un(b[2]), un(b[1]), un(b[0]), alpha as u8]);
    }
    rgba
}

/// Renders the cursor at `size` pixels. With `animate`, all steps of an
/// animated cursor; otherwise only the first.
pub fn render(path: &Path, size: u32, animate: bool) -> io::Result<Preview> {
    let cursor = load(path, size)?;
    let canvas = Canvas::new(size)?;
    let mut delays = timing(path);
    if !animate {
        delays.truncate(1);
    }
    let mut frames = Vec::with_capacity(delays.len());
    for step in 0..delays.len() as u32 {
        let black = canvas.draw(&cursor, step, false)?;
        let white = canvas.draw(&cursor, step, true)?;
        frames.push(Frame {
            rgba: unblend(&black, &white),
            width: size,
            height: size,
        });
    }
    Ok(Preview {
        frames,
        delays_ms: delays,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A 32x32 32-bit .cur: opaque red square in the top-left quarter,
    /// half-transparent blue square in the bottom-right one, rest transparent.
    pub(crate) fn build_cur() -> Vec<u8> {
        let n = 32u32;
        let mut pixels = Vec::new(); // bottom-up BGRA
        for y in (0..n).rev() {
            for x in 0..n {
                let px = match (x < 16, y < 16) {
                    (true, true) => [0, 0, 255, 255],
                    (false, false) => [255, 0, 0, 128],
                    _ => [0, 0, 0, 0],
                };
                pixels.extend(px);
            }
        }
        let mask = vec![0u8; (n * n / 8) as usize]; // AND mask, 4 bytes per row
        let mut dib = Vec::new();
        for v in [40u32, n, n * 2] {
            dib.extend(v.to_le_bytes());
        }
        dib.extend(1u16.to_le_bytes());
        dib.extend(32u16.to_le_bytes());
        dib.extend([0u8; 24]);
        dib.extend(pixels);
        dib.extend(mask);
        let mut out = Vec::new();
        out.extend([0, 0, 2, 0, 1, 0]); // reserved, type = cursor, count
        out.extend([n as u8, n as u8, 0, 0]);
        out.extend(3u16.to_le_bytes()); // hotspot x
        out.extend(4u16.to_le_bytes()); // hotspot y
        out.extend((dib.len() as u32).to_le_bytes());
        out.extend(22u32.to_le_bytes());
        out.extend(dib);
        out
    }

    pub(crate) fn temp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .subsec_nanos();
        let dir = std::env::temp_dir().join(format!("cci-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn unblend_recovers_alpha_and_colour() {
        // Opaque red, transparent, half-transparent blue (BGRA on black / white).
        let black = [0, 0, 255, 0, 0, 0, 0, 0, 128, 0, 0, 0];
        let white = [0, 0, 255, 0, 255, 255, 255, 0, 255, 127, 127, 0];
        let rgba = unblend(&black, &white);
        assert_eq!(&rgba[0..4], &[255, 0, 0, 255]);
        assert_eq!(rgba[7], 0);
        assert_eq!(&rgba[8..12], &[0, 0, 255, 128]);
    }

    #[test]
    fn renders_static_and_animated_cursors() {
        let dir = temp_dir("preview");
        let cur = dir.join("a.cur");
        std::fs::write(&cur, build_cur()).unwrap();
        assert!(is_valid_cursor(&cur));
        let p = render(&cur, 32, true).unwrap();
        assert_eq!((p.frames.len(), p.delays_ms.len()), (1, 1));
        let px = |x: usize, y: usize| &p.frames[0].rgba[(y * 32 + x) * 4..][..4];
        assert_eq!(px(2, 2), &[255, 0, 0, 255]);
        assert_eq!(px(20, 2)[3], 0);
        let blue = px(20, 20);
        assert!(
            blue[2] > 200 && (110..=145).contains(&blue[3]),
            "half-transparent blue, got {blue:?}"
        );

        let ani = dir.join("b.ani");
        let frame = build_cur();
        std::fs::write(
            &ani,
            crate::ani::tests::build_ani(&[frame.clone(), frame.clone(), frame], 3, None),
        )
        .unwrap();
        assert!(is_valid_cursor(&ani));
        let p = render(&ani, 48, true).unwrap();
        assert_eq!(p.frames.len(), 3);
        assert_eq!(p.delays_ms, vec![48, 48, 48]);
        assert_eq!(p.frames[2].rgba.len(), 48 * 48 * 4);
        assert_eq!(render(&ani, 48, false).unwrap().frames.len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn crop_keeps_union_of_visible_pixels() {
        let frame = |px: &[(usize, usize)]| {
            let mut rgba = vec![0u8; 8 * 8 * 4];
            for &(x, y) in px {
                rgba[(y * 8 + x) * 4 + 3] = 255;
            }
            Frame {
                rgba,
                width: 8,
                height: 8,
            }
        };
        let mut frames = vec![frame(&[(1, 2)]), frame(&[(4, 5)])];
        crop_to_content(&mut frames);
        assert_eq!((frames[0].width, frames[0].height), (4, 4));
        assert_eq!(frames[0].rgba[3], 255); // (1,2) is now the top-left pixel
        assert_eq!(frames[1].rgba[(3 * 4 + 3) * 4 + 3], 255); // (4,5) -> (3,3)
        let mut empty = vec![frame(&[])];
        crop_to_content(&mut empty);
        assert_eq!(empty[0].width, 8);
    }

    /// Local check against a real cursor pack, which is not part of the
    /// repository: `CCI_SAMPLE_DIR=<folder> cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn sample_pack_maps_and_renders() {
        let dir = std::path::PathBuf::from(std::env::var_os("CCI_SAMPLE_DIR").expect("set CCI_SAMPLE_DIR"));
        let files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
        let stems: Vec<String> = files
            .iter()
            .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
            .collect();
        let refs: Vec<&str> = stems.iter().map(String::as_str).collect();
        let result = crate::mapping::assign_by_name(&refs);
        for (role, slot) in crate::roles::ROLES.iter().zip(&result.slots) {
            let crate::mapping::Slot::Assigned(f) = slot else {
                panic!("{} not assigned: {slot:?}", role.label)
            };
            let p = render(&files[*f], 64, true).unwrap();
            assert!(
                p.frames.iter().all(|f| f.rgba.chunks(4).any(|px| px[3] > 0)),
                "{} renders empty",
                role.label
            );
            println!("{:<22} {:<32} {} frames", role.label, stems[*f], p.frames.len());
        }
    }

    #[test]
    fn rejects_non_cursor_files() {
        let dir = temp_dir("invalid");
        let bad = dir.join("bad.cur");
        std::fs::write(&bad, b"definitely not a cursor").unwrap();
        assert!(!is_valid_cursor(&bad));
        assert!(render(&bad, 32, false).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
