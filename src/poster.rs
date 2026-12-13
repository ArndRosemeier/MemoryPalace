//! A video's poster: the still picture the system's own file browser shows
//! for it, hung with a gilt play button until the video plays (video.rs).
//!
//! On Windows the poster comes from the shell's thumbnail handlers
//! (`IShellItemImageFactory`), the same frame Explorer shows, so it reads
//! every format Windows can preview (MOV/HEVC once the HEVC extension is
//! installed). Elsewhere there is none yet, and the video shows a dark
//! screen with its play button, counted on the HUD. The frame is upright
//! and has the video's own shape, which its panel has too (mov.rs).

use image::RgbaImage;
use std::path::Path;

/// The poster of the video at `path`, at most `long` pixels on its long side.
pub fn grab(path: &Path, long: u32) -> Result<RgbaImage, String> {
    imp::grab(path, long)
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn grab(_path: &Path, _long: u32) -> Result<RgbaImage, String> {
        Err("video posters come from Windows' thumbnails; not on this system yet".into())
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::c_void;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HGDIOBJ,
    };
    use windows::Win32::System::Com::{CoInitializeEx, IBindCtx, COINIT_MULTITHREADED};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_RESIZETOFIT, SIIGBF_THUMBNAILONLY};

    pub fn grab(path: &Path, long: u32) -> Result<RgbaImage, String> {
        // SAFETY: plain COM and GDI calls on this thread; every handle made
        // here is released here, and the pixel buffer is as large as the
        // bitmap GetDIBits is told to write.
        unsafe {
            // Once per loader thread; later calls only report it was done.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wide = HSTRING::from(path.as_os_str());
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(&wide, None::<&IBindCtx>).map_err(|e| format!("Windows cannot open the video: {e}"))?;
            let side = long.min(2048) as i32;
            // THUMBNAILONLY: a real frame or an error, never the file type's icon.
            let bitmap = factory
                .GetImage(SIZE { cx: side, cy: side }, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY)
                .map_err(|e| format!("Windows has no picture for this video (is its codec installed?): {e}"))?;
            let mut bm = BITMAP::default();
            let got = GetObjectW(HGDIOBJ(bitmap.0), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut c_void));
            let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
            if got == 0 || w <= 0 || h <= 0 {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
                return Err("Windows gave an empty picture for this video".into());
            }
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down rows
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut px = vec![0u8; w as usize * h as usize * 4];
            let dc = CreateCompatibleDC(None);
            let lines = GetDIBits(dc, bitmap, 0, h as u32, Some(px.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(HGDIOBJ(bitmap.0));
            if lines != h {
                return Err(format!("Windows gave {lines} of {h} lines of this video's picture"));
            }
            for p in px.chunks_exact_mut(4) {
                p.swap(0, 2); // BGRA to RGBA
                p[3] = 255;
            }
            RgbaImage::from_raw(w as u32, h as u32, px).ok_or_else(|| "video picture has a wrong size".into())
        }
    }
}
