//! develop.rs — the photo maths, kept apart from the UI so it can be tested.
//! WHY: the preview and the export must give the same look, so both call `develop`.
//! FLOW: main.rs (sliders) -> Settings -> develop() -> preview texture / saved file.

use image::RgbaImage;

/// All slider values. The original photo is never changed ("non-destructive").
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Settings {
    pub exposure: f32,
    pub contrast: f32,
    pub warmth: f32,
    pub saturation: f32,
    pub vignette: f32,
    /// Quarter turns to the right (0..=3), then a mirror, then a crop around the middle.
    pub turns: u8,
    pub flip: bool,
    /// Width : height of the crop; (0, 0) keeps the whole photo.
    pub crop: (u8, u8),
}

impl Default for Settings {
    /// Neutral values: the photo must come out exactly as it went in.
    fn default() -> Self {
        Self { exposure: 0.0, contrast: 1.0, warmth: 0.0, saturation: 1.0, vignette: 0.0, turns: 0, flip: false, crop: (0, 0) }
    }
}

/// Turn, mirror and crop. WHY before the colours: the vignette must follow the new edges.
pub fn reshape(src: &RgbaImage, s: &Settings) -> RgbaImage {
    use image::imageops::{crop_imm, flip_horizontal, rotate180, rotate270, rotate90};
    let mut img = match s.turns % 4 {
        1 => rotate90(src),
        2 => rotate180(src),
        3 => rotate270(src),
        _ => src.clone(),
    };
    if s.flip {
        img = flip_horizontal(&img);
    }
    let (a, b) = (s.crop.0 as u32, s.crop.1 as u32);
    if a > 0 && b > 0 {
        let (w, h) = img.dimensions();
        // the biggest box of this shape that fits
        let (cw, ch) = if w * b > h * a { ((h * a / b).max(1), h) } else { (w, (w * b / a).max(1)) };
        img = crop_imm(&img, (w - cw) / 2, (h - ch) / 2, cw, ch).to_image();
    }
    img
}

/// Applies the settings and returns the new picture + a 32-bar brightness histogram.
pub fn develop(src: &RgbaImage, s: &Settings) -> (RgbaImage, [u32; 32]) {
    let shaped = reshape(src, s);
    let src = &shaped;
    let mut out = src.clone();
    let mut hist = [0u32; 32];
    let (w, h) = (src.width().max(1) as f32, src.height().max(1) as f32);
    let gain = 2.0f32.powf(s.exposure); // +1 exposure = twice the light, like a camera stop

    for (x, y, px) in out.enumerate_pixels_mut() {
        // Vignette: darker the further a pixel is from the centre.
        let dx = (x as f32 + 0.5) / w - 0.5;
        let dy = (y as f32 + 0.5) / h - 0.5;
        let vig = (1.0 - (dx * dx + dy * dy) * s.vignette * 2.4).clamp(0.0, 1.0);

        let mut c = [0.0f32; 3];
        for i in 0..3 {
            let lit = px[i] as f32 * gain * vig;
            c[i] = (lit - 128.0) * s.contrast + 128.0; // contrast pivots on mid grey
        }
        // Warmth: more red and less blue (or the other way round).
        c[0] += s.warmth * 35.0;
        c[2] -= s.warmth * 35.0;

        // Saturation: move each colour away from (or towards) its own grey value.
        let lum = 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2];
        for i in 0..3 {
            px[i] = (lum + (c[i] - lum) * s.saturation).round().clamp(0.0, 255.0) as u8;
        }
        let bin = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) / 8.0;
        hist[(bin as usize).min(31)] += 1;
    }
    (out, hist)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn photo() -> RgbaImage {
        RgbaImage::from_fn(64, 48, |x, y| image::Rgba([(x * 4) as u8, (y * 5) as u8, 90, 200]))
    }
    #[test]
    fn neutral_settings_change_nothing() {
        assert_eq!(develop(&photo(), &Settings::default()).0, photo());
    }
    #[test]
    fn histogram_counts_every_pixel() {
        assert_eq!(develop(&photo(), &Settings::default()).1.iter().sum::<u32>(), 64 * 48);
    }
    #[test]
    fn one_stop_doubles_light_and_alpha_stays() {
        let src = RgbaImage::from_pixel(4, 4, image::Rgba([50, 60, 70, 123]));
        let out = develop(&src, &Settings { exposure: 1.0, ..Default::default() }).0;
        assert_eq!(out.get_pixel(1, 1).0, [100, 120, 140, 123]);
    }
    #[test]
    fn zero_saturation_is_grey() {
        let out = develop(&photo(), &Settings { saturation: 0.0, ..Default::default() }).0;
        assert!(out.pixels().all(|p| p[0] == p[1] && p[1] == p[2]));
    }
    #[test]
    fn vignette_darkens_corner_not_centre() {
        let src = RgbaImage::from_pixel(101, 101, image::Rgba([200, 200, 200, 255]));
        let out = develop(&src, &Settings { vignette: 1.0, ..Default::default() }).0;
        assert!(out.get_pixel(0, 0)[0] < 120 && out.get_pixel(50, 50)[0] >= 199);
    }

    #[test]
    fn turn_flip_and_crop() {
        let mut i = RgbaImage::new(40, 20);
        i.put_pixel(0, 0, image::Rgba([9, 9, 9, 255]));
        let s = Settings { turns: 1, ..Default::default() };
        let r = reshape(&i, &s);
        assert_eq!((r.dimensions(), r.get_pixel(19, 0).0[0]), ((20, 40), 9));
        assert_eq!(reshape(&i, &Settings { flip: true, ..Default::default() }).get_pixel(39, 0).0[0], 9);
        assert_eq!(reshape(&i, &Settings { crop: (1, 1), ..Default::default() }).dimensions(), (20, 20));
        assert_eq!(reshape(&i, &Settings { crop: (9, 16), ..Default::default() }).dimensions(), (11, 20));
        assert_eq!(reshape(&RgbaImage::new(1, 1), &Settings { crop: (16, 9), ..Default::default() }).dimensions(), (1, 1));
    }
}
