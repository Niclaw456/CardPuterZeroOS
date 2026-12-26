//! App icons. `.desktop` icons are 100x100 RGBA PNGs; a tile shows 36 px. So
//! an icon is decoded once, area-averaged down, and kept as RGB565 plus alpha.

use crate::color::{Color, rgb};
use std::path::Path;

pub struct Image {
    pub w: i32,
    pub h: i32,
    pub px: Vec<Color>,
    pub alpha: Vec<u8>,
}

impl Image {
    /// Decodes a PNG and scales it to fit `size` x `size`, keeping its aspect.
    pub fn load_png(path: &Path, size: u32) -> Result<Image, String> {
        let mut imgs = load_png_sizes(path, &[size])?;
        imgs.pop()
            .ok_or_else(|| format!("{}: no image", path.display()))
    }

    /// As [`load_png`](Image::load_png), from PNG bytes in memory: one icon
    /// of the Store's pack.
    pub fn from_png(bytes: &[u8], size: u32) -> Result<Image, String> {
        decode(std::io::Cursor::new(bytes), size)
    }

    /// Fades the corners out to a round of `radius`, edges anti-aliased:
    /// done once, so a blit draws a rounded picture for free.
    pub fn round(&mut self, radius: i32) {
        let r = radius.min(self.w / 2).min(self.h / 2).max(0);
        let rf = r as f32;
        for dy in 0..r {
            for dx in 0..r {
                // From this pixel's centre to the corner circle's centre.
                let (fx, fy) = (rf - dx as f32 - 0.5, rf - dy as f32 - 0.5);
                let cover = (rf + 0.5 - (fx * fx + fy * fy).sqrt()).clamp(0.0, 1.0);
                if cover >= 1.0 {
                    continue;
                }
                for (x, y) in [
                    (dx, dy),
                    (self.w - 1 - dx, dy),
                    (dx, self.h - 1 - dy),
                    (self.w - 1 - dx, self.h - 1 - dy),
                ] {
                    let i = (y * self.w + x) as usize;
                    self.alpha[i] = (self.alpha[i] as f32 * cover).round() as u8;
                }
            }
        }
    }
}

/// As [`Image::load_png`] for each of `sizes`, from one decode. Not on
/// `Image`, which the SDK promises.
pub fn load_png_sizes(path: &Path, sizes: &[u32]) -> Result<Vec<Image>, String> {
    let at = |e: String| format!("{}: {e}", path.display());
    let file = std::fs::File::open(path).map_err(|e| at(e.to_string()))?;
    let (rgba, w, h) = decode_rgba(std::io::BufReader::new(file)).map_err(at)?;
    Ok(sizes.iter().map(|&s| scale_rgba(&rgba, w, h, s)).collect())
}

fn decode<R: std::io::BufRead + std::io::Seek>(r: R, size: u32) -> Result<Image, String> {
    let (rgba, w, h) = decode_rgba(r)?;
    Ok(scale_rgba(&rgba, w, h, size))
}

/// Decodes a PNG to straight RGBA. Bounded, so a hostile file costs no more
/// than a big one: an app's icon is any file it names.
fn decode_rgba<R: std::io::BufRead + std::io::Seek>(
    r: R,
) -> Result<(Vec<[u8; 4]>, u32, u32), String> {
    let limits = png::Limits {
        bytes: (SHRINK_PIXELS * 8) as usize,
    };
    let mut dec = png::Decoder::new_with_limits(r, limits);
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let (w, h) = reader.info().size();
    if w as u64 * h as u64 > SHRINK_PIXELS {
        return Err(format!("{w}x{h} is too big"));
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let px = buf.get(..info.buffer_size()).ok_or("short frame")?;
    let rgba = to_rgba(px, info.color_type);
    if rgba.len() != (info.width as usize) * (info.height as usize) {
        return Err("short frame".into());
    }
    Ok((rgba, info.width, info.height))
}

/// Whether `path` starts as a PNG of a size [`Image::load_png`] takes, read
/// from its header alone.
pub fn png_file_ok(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 24];
    let read = std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head));
    read.is_ok()
        && png_size(&head)
            .is_some_and(|(w, h)| w > 0 && h > 0 && w as u64 * h as u64 <= SHRINK_PIXELS)
}

fn to_rgba(buf: &[u8], ct: png::ColorType) -> Vec<[u8; 4]> {
    match ct {
        png::ColorType::Rgba => buf
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| [p[0], p[1], p[2], p[3]])
            .collect(),
        png::ColorType::Rgb => buf
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => buf
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        _ => buf.iter().map(|&g| [g, g, g, 255]).collect(),
    }
}

/// Box filter in premultiplied space, so transparent edges do not bleed dark
/// fringes into the result.
fn scale_rgba(src: &[[u8; 4]], sw: u32, sh: u32, size: u32) -> Image {
    let (dw, dh, out) = box_rgba(src, sw, sh, size);
    Image {
        w: dw as i32,
        h: dh as i32,
        px: out.iter().map(|&[r, g, b, _]| rgb(r, g, b)).collect(),
        alpha: out.iter().map(|p| p[3]).collect(),
    }
}

/// Scales RGBA to fit `size` x `size`, keeping its aspect: straight RGBA
/// out, averaged with alpha as weight.
fn box_rgba(src: &[[u8; 4]], sw: u32, sh: u32, size: u32) -> (u32, u32, Vec<[u8; 4]>) {
    let s = size as f32 / sw.max(sh).max(1) as f32;
    let dw = ((sw as f32 * s).round() as u32).max(1);
    let dh = ((sh as f32 * s).round() as u32).max(1);
    let mut out = Vec::with_capacity((dw * dh) as usize);
    for dy in 0..dh {
        let y0 = dy * sh / dh;
        let y1 = ((dy + 1) * sh / dh).max(y0 + 1);
        for dx in 0..dw {
            let x0 = dx * sw / dw;
            let x1 = ((dx + 1) * sw / dw).max(x0 + 1);
            let mut acc = [0u32; 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    let [r, g, b, a] = src.get((y * sw + x) as usize).copied().unwrap_or_default();
                    let a32 = a as u32;
                    acc[0] += r as u32 * a32;
                    acc[1] += g as u32 * a32;
                    acc[2] += b as u32 * a32;
                    acc[3] += a32;
                }
            }
            let n = (x1 - x0) * (y1 - y0);
            let a = acc[3];
            if a == 0 {
                out.push([0; 4]);
            } else {
                let div = |v: u32| (v / a) as u8;
                out.push([div(acc[0]), div(acc[1]), div(acc[2]), (a / n) as u8]);
            }
        }
    }
    (dw, dh, out)
}

/// A PNG's width and height from its header, without decoding it.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.get(..8)? != b"\x89PNG\r\n\x1a\n" || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let be = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    Some((be(16)?, be(20)?))
}

/// The most pixels [`shrink_png`] decodes: a 2048 px square, 16 MB as RGBA.
const SHRINK_PIXELS: u64 = 2048 * 2048;

/// Decodes PNG bytes and encodes them again as an RGBA PNG that fits
/// `size` x `size`: an app icon from M5's registry, for the Store's pack.
/// The decode is bounded, so a hostile file costs no more than a big one.
pub fn shrink_png(bytes: &[u8], size: u32) -> Result<Vec<u8>, String> {
    let (w, h) = png_size(bytes).ok_or("not a PNG")?;
    if w == 0 || h == 0 || w as u64 * h as u64 > SHRINK_PIXELS {
        return Err(format!("{w}x{h} is too big"));
    }
    let (rgba, w, h) = decode_rgba(std::io::Cursor::new(bytes))?;
    let (dw, dh, out) = box_rgba(&rgba, w, h, size);
    let mut png = Vec::new();
    let mut enc = png::Encoder::new(&mut png, dw, dh);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    // The Store's app holds the whole pack in memory.
    enc.set_compression(png::Compression::Best);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(out.as_flattened())
        .map_err(|e| e.to_string())?;
    wr.finish().map_err(|e| e.to_string())?;
    Ok(png)
}

#[cfg(test)]
mod round_tests {
    use super::*;

    fn png_of(w: u32, h: u32, px: [u8; 4]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let data: Vec<u8> = (0..w * h).flat_map(|_| px).collect();
        enc.write_header().unwrap().write_image_data(&data).unwrap();
        out
    }

    #[test]
    fn an_icon_shrinks_to_fit_and_reads_back() {
        let big = png_of(256, 128, [200, 100, 50, 255]);
        assert_eq!(png_size(&big), Some((256, 128)));
        let small = shrink_png(&big, 48).unwrap();
        assert_eq!(png_size(&small), Some((48, 24)));
        let img = Image::from_png(&small, 48).unwrap();
        assert_eq!((img.w, img.h), (48, 24));
        assert_eq!(img.alpha[0], 255);
        assert_eq!(img.px[0], rgb(200, 100, 50));
    }

    #[test]
    fn one_decode_gives_every_size_and_a_header_read_vets_the_file() {
        let dir = std::env::temp_dir().join(format!("gh0st-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("good.png");
        std::fs::write(&good, png_of(100, 50, [10, 20, 30, 255])).unwrap();
        let imgs = load_png_sizes(&good, &[28, 12]).unwrap();
        assert_eq!((imgs[0].w, imgs[0].h), (28, 14));
        assert_eq!((imgs[1].w, imgs[1].h), (12, 6));
        assert_eq!(Image::load_png(&good, 28).unwrap().px, imgs[0].px);
        assert!(png_file_ok(&good));
        let junk = dir.join("junk.png");
        std::fs::write(&junk, b"not a png at all, longer than a header").unwrap();
        assert!(!png_file_ok(&junk));
        assert!(!png_file_ok(&dir.join("missing.png")));
        let mut huge = png_of(4, 4, [0; 4]);
        huge[16..20].copy_from_slice(&5000u32.to_be_bytes());
        huge[20..24].copy_from_slice(&5000u32.to_be_bytes());
        let huge_path = dir.join("huge.png");
        std::fs::write(&huge_path, &huge).unwrap();
        assert!(!png_file_ok(&huge_path));
        assert!(Image::load_png(&huge_path, 28).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_or_huge_icon_is_refused_without_a_panic() {
        assert!(shrink_png(b"junk", 48).is_err());
        let mut huge = png_of(4, 4, [0; 4]);
        // The header says 5000x5000: refused before any decode.
        huge[16..20].copy_from_slice(&5000u32.to_be_bytes());
        huge[20..24].copy_from_slice(&5000u32.to_be_bytes());
        assert!(shrink_png(&huge, 48).is_err());
        let good = png_of(64, 64, [1, 2, 3, 255]);
        let mut seed = 0x2545_f491u32;
        for _ in 0..300 {
            let mut m = good.clone();
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let i = seed as usize % m.len();
            m[i] ^= (seed >> 8) as u8 | 1;
            m.truncate(m.len() - (seed as usize >> 20) % 16);
            let _ = shrink_png(&m, 48);
        }
    }

    #[test]
    fn rounding_clears_the_corner_and_keeps_the_middle() {
        let mut img = Image {
            w: 20,
            h: 20,
            px: vec![0; 400],
            alpha: vec![255; 400],
        };
        img.round(6);
        assert_eq!(img.alpha[0], 0, "the corner pixel goes");
        assert_eq!(img.alpha[19], 0);
        assert_eq!(img.alpha[399], 0);
        assert_eq!(img.alpha[10 * 20 + 10], 255, "the middle stays");
        assert_eq!(img.alpha[6], 255, "past the radius on the top edge stays");
        assert!(img.alpha[20 + 1] < 255, "the curve is soft");
    }
}
