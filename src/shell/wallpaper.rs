//! Reads the current wallpaper (per monitor) with IDesktopWallpaper and decodes
//! it with WIC at low resolution. Only the wallpaper image file is read: the
//! screen itself is never captured, so no other windows can leak in.

use super::WallpaperSource;
use crate::types::RgbImage;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat24bppRGB, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};

pub struct ShellWallpaper;

fn color_to_rgb(c: u32) -> [u8; 3] {
    [(c & 0xFF) as u8, ((c >> 8) & 0xFF) as u8, ((c >> 16) & 0xFF) as u8]
}

fn decode(path: &str, w: u32, h: u32) -> Option<RgbImage> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let wp: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let dec = factory
            .CreateDecoderFromFilename(PCWSTR(wp.as_ptr()), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut sw, mut sh) = (0u32, 0u32);
        frame.GetSize(&mut sw, &mut sh).ok()?;
        if sw == 0 || sh == 0 {
            return None;
        }
        // "Fill" semantics: crop the source to the monitor's aspect ratio, centred.
        let target = w as f64 / h as f64;
        let src = sw as f64 / sh as f64;
        let (cw, ch) = if src > target { ((sh as f64 * target) as u32, sh) } else { (sw, (sw as f64 / target) as u32) };
        let clipper = factory.CreateBitmapClipper().ok()?;
        let rc = windows::Win32::Graphics::Imaging::WICRect { X: ((sw - cw) / 2) as i32, Y: ((sh - ch) / 2) as i32, Width: cw as i32, Height: ch as i32 };
        clipper.Initialize(&frame, &rc).ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler.Initialize(&clipper, w, h, WICBitmapInterpolationModeFant).ok()?;
        let conv = factory.CreateFormatConverter().ok()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat24bppRGB, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let stride = w * 3;
        let mut buf = vec![0u8; (stride * h) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut buf).ok()?;
        Some(RgbImage { w: w as usize, h: h as usize, data: buf })
    }
}

impl WallpaperSource for ShellWallpaper {
    fn wallpaper(&self, index: usize, w: usize, h: usize) -> RgbImage {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            let Ok(dw) = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_ALL_LOCAL) else {
                return RgbImage::new(w, h, [0, 80, 160]);
            };
            let bg = dw.GetBackgroundColor().map(|c| color_to_rgb(c.0)).unwrap_or([0, 80, 160]);
            let count = dw.GetMonitorDevicePathCount().unwrap_or(0);
            if index as u32 >= count {
                return RgbImage::new(w, h, bg);
            }
            let Ok(id) = dw.GetMonitorDevicePathAt(index as u32) else {
                return RgbImage::new(w, h, bg);
            };
            let path = dw.GetWallpaper(PCWSTR(id.0)).ok();
            CoTaskMemFree(Some(id.0 as *const _));
            let path_s = path.and_then(|p: PWSTR| {
                let s = p.to_string().ok();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            });
            match path_s {
                Some(p) if !p.is_empty() => decode(&p, w as u32, h as u32).unwrap_or_else(|| RgbImage::new(w, h, bg)),
                _ => RgbImage::new(w, h, bg),
            }
        }
    }
}

const CLSCTX_ALL_LOCAL: windows::Win32::System::Com::CLSCTX = windows::Win32::System::Com::CLSCTX_ALL;
