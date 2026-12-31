//! The band of glass on Home over a wallpaper or a see-through window: the squares it dissolves into are holes, so
//! what lies behind the page shows through them. On a plain page `GlassBand` paints the squares in the page's colour.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]

use slint::{ComponentHandle, Image, Rgba8Pixel, SharedPixelBuffer};

use crate::ui::{AppWindow, GlassUi};

/// Width of the whole pattern of squares at its own size, in window units.
const PATTERN: f32 = 1164.0;

pub fn install(window: &AppWindow) {
    window
        .global::<GlassUi>()
        .on_melted(|glass, fade, width, height, scale| {
            let (Some(glass), Some(fade)) = (glass.to_rgba8(), fade.to_rgba8()) else {
                return Image::default();
            };
            let (w, h) = (width.max(0) as u32, height.max(0) as u32);
            Image::from_rgba8(melt(&glass, &fade, w, h, PATTERN * scale))
        });
}

/// `glass` over the whole of `w` x `h` (its top kept, the sides cut), without the squares of `fade`, which stands at
/// the bottom and is `pattern` pixels wide or as wide as the band.
fn melt(
    glass: &SharedPixelBuffer<Rgba8Pixel>,
    fade: &SharedPixelBuffer<Rgba8Pixel>,
    w: u32,
    h: u32,
    pattern: f32,
) -> SharedPixelBuffer<Rgba8Pixel> {
    let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    let (gw, gh) = (glass.width() as usize, glass.height() as usize);
    let (fw, fh) = (fade.width() as usize, fade.height() as usize);
    if w == 0 || h == 0 || gw == 0 || gh == 0 || fw == 0 || fh == 0 {
        return out;
    }
    let (from, holes) = (glass.as_slice(), fade.as_slice());
    let step = (gw as f32 / w as f32).min(gh as f32 / h as f32);
    let left = (gw as f32 - w as f32 * step) / 2.0;
    let cell = fw as f32 / pattern.max(w as f32);
    let top = h as f32 - fh as f32 / cell;
    for (y, row) in out
        .make_mut_slice()
        .chunks_exact_mut(w as usize)
        .enumerate()
    {
        let sy = ((y as f32 + 0.5) * step - 0.5).clamp(0.0, (gh - 1) as f32);
        let (y0, ty) = (sy as usize, sy.fract());
        let y1 = (y0 + 1).min(gh - 1);
        let hole = (y as f32 + 0.5 - top) * cell;
        for (x, pixel) in row.iter_mut().enumerate() {
            let hx = ((x as f32 + 0.5) * cell) as usize;
            if hole >= 0.0 && holes[(hole as usize).min(fh - 1) * fw + hx.min(fw - 1)].a > 127 {
                continue;
            }
            let sx = (left + (x as f32 + 0.5) * step - 0.5).clamp(0.0, (gw - 1) as f32);
            let (x0, tx) = (sx as usize, sx.fract());
            let x1 = (x0 + 1).min(gw - 1);
            let [near, right, below, far] =
                [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| from[y * gw + x]);
            let mix = |of: fn(&Rgba8Pixel) -> u8| {
                let across = |from: &Rgba8Pixel, to: &Rgba8Pixel| {
                    let start = f32::from(of(from));
                    start + (f32::from(of(to)) - start) * tx
                };
                let (upper, lower) = (across(&near, &right), across(&below, &far));
                (upper + (lower - upper) * ty).round() as u8
            };
            *pixel = Rgba8Pixel::new(mix(|p| p.r), mix(|p| p.g), mix(|p| p.b), 255);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn squares_are_holes_and_the_rest_is_glass() {
        let mut glass = SharedPixelBuffer::<Rgba8Pixel>::new(2, 2);
        glass.make_mut_slice().fill(Rgba8Pixel::new(9, 8, 7, 255));
        let mut fade = SharedPixelBuffer::<Rgba8Pixel>::new(2, 1);
        fade.make_mut_slice()[1] = Rgba8Pixel::new(1, 1, 1, 255);
        // The pattern is 4 wide and 2 high at the bottom of a band of 4 x 4.
        let out = melt(&glass, &fade, 4, 4, 4.0);
        let alpha: Vec<u8> = out.as_slice().iter().map(|p| p.a).collect();
        assert_eq!(alpha[..8], [255; 8]);
        assert_eq!(alpha[8..12], [255, 255, 0, 0]);
        assert_eq!(out.as_slice()[0], Rgba8Pixel::new(9, 8, 7, 255));
        assert_eq!(melt(&glass, &fade, 0, 4, 4.0).width(), 0);
    }
}
