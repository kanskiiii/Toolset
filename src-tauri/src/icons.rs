//! The picture a program carries in its own file.
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Graphics::Gdi::{BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, HBITMAP, ReleaseDC};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW};

/// Sharp at 28 dots, also on a screen set to 150 %.
const SIDE: i32 = 48;

/// Red, green, blue and see-through for each dot, row by row. Nothing when the file has no icon.
pub fn of(path: &str) -> Option<Vec<u8>> {
    // Only a file on a drive of this PC: opening one on another computer would sign in there.
    let b = path.as_bytes();
    if !(b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\') {
        return None;
    }
    let mut name = [0u16; 260];
    let wide: Vec<u16> = Path::new(path).as_os_str().encode_wide().collect();
    // shortcut: this Windows call takes at most 259 letters, longer paths keep the letter tile.
    name.get_mut(..wide.len()).filter(|n| n.len() < 260)?.copy_from_slice(&wide);
    let mut icon = [HICON::default()];
    // SAFETY: the name ends in a zero, and the icon and its two bitmaps are given back below.
    unsafe {
        let n = PrivateExtractIconsW(&name, 0, SIDE, SIDE, Some(&mut icon), None, 0);
        if n == 0 || n == u32::MAX || icon[0].is_invalid() {
            return None;
        }
        let mut info = ICONINFO::default();
        let known = GetIconInfo(icon[0], &mut info).is_ok();
        let dots = if known { read(info.hbmColor).map(|c| finished(c, || read(info.hbmMask))) } else { None };
        if known {
            let _ = DeleteObject(info.hbmColor.into());
            let _ = DeleteObject(info.hbmMask.into());
        }
        let _ = DestroyIcon(icon[0]);
        dots
    }
}

fn read(bitmap: HBITMAP) -> Option<Vec<u8>> {
    if bitmap.is_invalid() {
        return None;
    }
    let mut dots = vec![0u8; (SIDE * SIDE * 4) as usize];
    // A height below zero means the first row is the top one.
    let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: SIDE, biHeight: -SIDE, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let mut info = BITMAPINFO { bmiHeader: head, ..Default::default() };
    // SAFETY: `dots` holds exactly the rows asked for.
    let rows = unsafe {
        let dc = GetDC(None);
        let rows = GetDIBits(dc, bitmap, 0, SIDE as u32, Some(dots.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        rows
    };
    (rows == SIDE).then_some(dots)
}

/// Windows has blue first. Old icons say with a second picture, black where they are solid, what is see-through.
fn finished(mut dots: Vec<u8>, mask: impl Fn() -> Option<Vec<u8>>) -> Vec<u8> {
    let old = dots.iter().skip(3).step_by(4).all(|a| *a == 0);
    let mask = if old { mask() } else { None };
    for (i, d) in dots.chunks_exact_mut(4).enumerate() {
        d.swap(0, 2);
        if old {
            d[3] = if mask.as_ref().is_some_and(|m| m[i * 4] != 0) { 0 } else { 255 };
        }
    }
    dots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_come_from_programs_on_this_pc_only() {
        let dir = std::env::var("SystemRoot").unwrap();
        let dots = of(&format!(r"{dir}\explorer.exe")).expect("Explorer has an icon");
        assert_eq!(dots.len(), (SIDE * SIDE * 4) as usize);
        assert!(dots.iter().skip(3).step_by(4).any(|a| *a == 255) && dots.iter().skip(3).step_by(4).any(|a| *a == 0));
        assert!([r"\\server\share\a.exe", r"C:\missing.exe", "", "C:", &format!(r"C:\{}.exe", "a".repeat(300))].iter().all(|p| of(p).is_none()));
    }

    #[test]
    fn old_icons_get_their_see_through_part_from_the_mask() {
        assert_eq!(finished(vec![1, 2, 3, 0, 4, 5, 6, 0], || Some(vec![0, 0, 0, 0, 255, 255, 255, 0])), [3, 2, 1, 255, 6, 5, 4, 0]);
        assert_eq!(finished(vec![1, 2, 3, 9], || None), [3, 2, 1, 9]);
    }
}
