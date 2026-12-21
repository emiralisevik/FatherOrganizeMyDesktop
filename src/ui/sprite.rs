//! Maestro Grumbleton, drawn in the window header. Sprite strips are packed by
//! `res/art_src/pack.py` as `FSPR` + u16 frame_w, frame_h, frames, ms + RGBA.

use windows::Win32::Graphics::Gdi::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anim {
    Idle,
    Busy,
    Scream,
    Approve,
}

pub struct Strip {
    pub w: i32,
    pub h: i32,
    pub frames: i32,
    pub ms: u32,
    /// premultiplied BGRA, frames side by side (row stride = w * frames * 4)
    bgra: Vec<u8>,
}

impl Strip {
    pub fn parse(b: &[u8]) -> Option<Strip> {
        if b.len() < 12 || &b[..4] != b"FSPR" {
            return None;
        }
        let r = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as i32;
        let (w, h, frames, ms) = (r(4), r(6), r(8), r(10) as u32);
        let n = (w * h * frames * 4) as usize;
        let px = b.get(12..12 + n)?;
        // input: frame after frame, each w*h RGBA. output: one wide strip.
        let sw = w * frames;
        let mut bgra = vec![0u8; n];
        for f in 0..frames {
            for y in 0..h {
                for x in 0..w {
                    let s = (((f * h + y) * w + x) * 4) as usize;
                    let d = ((y * sw + f * w + x) * 4) as usize;
                    let a = px[s + 3] as u32;
                    bgra[d] = (px[s + 2] as u32 * a / 255) as u8;
                    bgra[d + 1] = (px[s + 1] as u32 * a / 255) as u8;
                    bgra[d + 2] = (px[s] as u32 * a / 255) as u8;
                    bgra[d + 3] = a as u8;
                }
            }
        }
        Some(Strip { w, h, frames, ms, bgra })
    }

    /// Draws `frame` with its bottom-left at (`x`, `bottom`) at integer `zoom`.
    pub unsafe fn draw(&self, hdc: HDC, frame: i32, x: i32, bottom: i32, zoom: i32) {
        let sw = self.w * self.frames;
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: sw,
                biHeight: -self.h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mem = CreateCompatibleDC(hdc);
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(dib) = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem);
            return;
        };
        std::ptr::copy_nonoverlapping(self.bgra.as_ptr(), bits as *mut u8, self.bgra.len());
        let old = SelectObject(mem, dib);
        let f = frame.rem_euclid(self.frames.max(1));
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = AlphaBlend(hdc, x, bottom - self.h * zoom, self.w * zoom, self.h * zoom, mem, f * self.w, 0, self.w, self.h, blend);
        SelectObject(mem, old);
        let _ = DeleteObject(dib);
        let _ = DeleteDC(mem);
    }
}

pub struct Sprites {
    pub idle: Strip,
    pub busy: Strip,
    pub scream: Strip,
    pub approve: Strip,
}

impl Sprites {
    pub fn load() -> Option<Sprites> {
        Some(Sprites {
            idle: Strip::parse(include_bytes!("../../res/sprites/idle.rgba"))?,
            busy: Strip::parse(include_bytes!("../../res/sprites/busy.rgba"))?,
            scream: Strip::parse(include_bytes!("../../res/sprites/scream.rgba"))?,
            approve: Strip::parse(include_bytes!("../../res/sprites/approve.rgba"))?,
        })
    }

    pub fn get(&self, a: Anim) -> &Strip {
        match a {
            Anim::Idle => &self.idle,
            Anim::Busy => &self.busy,
            Anim::Scream => &self.scream,
            Anim::Approve => &self.approve,
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sprites_parse() {
        let s = super::Sprites::load().expect("sprite strips");
        assert!(s.busy.frames >= 2 && s.busy.w > 0 && s.busy.h > 0);
        assert_eq!(s.idle.w, s.busy.w);
    }
}
