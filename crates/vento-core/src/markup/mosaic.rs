//! The Blur shape's mosaic: the area becomes flat blocks, each the mean of
//! the original pixels it covers, so nothing under it can be read back.

use super::Picture;
use super::shape::Rect;

/// A rectangle of whole pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    /// Left column.
    pub x: u32,
    /// Top row.
    pub y: u32,
    /// Width in pixels, at least 1.
    pub w: u32,
    /// Height in pixels, at least 1.
    pub h: u32,
}

/// Mosaic block side in picture pixels for a picture whose longer side is
/// `long_side`: a fortieth of it, never below 12.
pub fn block_size(long_side: u32) -> u32 {
    ((long_side as f32 / 40.0).round() as u32).max(12)
}

/// The whole pixels `rect` covers on a `width` by `height` picture: edges
/// rounded to the nearest pixel and held to the picture. `None` when
/// nothing is left.
pub fn pixel_bounds(rect: Rect, width: u32, height: u32) -> Option<PixelRect> {
    let r = rect.normalized();
    let edge = |v: f32, max: u32| (v.round().max(0.0) as u32).min(max);
    let (x0, x1) = (edge(r.x, width), edge(r.x + r.w, width));
    let (y0, y1) = (edge(r.y, height), edge(r.y + r.h, height));
    (x1 > x0 && y1 > y0).then_some(PixelRect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    })
}

/// Pixelates the part of `rect` inside `src` and returns it as straight
/// RGBA, rows top-down, sized as [`pixel_bounds`] gives. Blocks are `block`
/// pixels square and start at the rectangle's own rounded top-left, so they
/// stay put when the rectangle runs off the picture; a block cut by the
/// edge is the mean of the pixels it does cover. The mean weighs colour by
/// alpha, so clear pixels do not darken a block. Empty when the rectangle
/// misses the picture.
pub fn pixelate(src: &Picture, rect: Rect, block: u32) -> Vec<u8> {
    let Some(area) = pixel_bounds(rect, src.width, src.height) else {
        return Vec::new();
    };
    let r = rect.normalized();
    let block = block.max(1) as i64;
    let (ox, oy) = (r.x.round() as i64, r.y.round() as i64);
    // Index of the block holding picture column or row `v`.
    let cell = |v: u32, o: i64| (v as i64 - o).div_euclid(block);
    let first_col = cell(area.x, ox);
    let cols = (cell(area.x + area.w - 1, ox) - first_col + 1) as usize;
    let stride = src.width as usize * 4;
    let mut out = vec![0u8; area.w as usize * area.h as usize * 4];
    let mut row = area.y;
    while row < area.y + area.h {
        // The rows of this band of blocks.
        let band_end = ((oy + (cell(row, oy) + 1) * block) as u32).min(area.y + area.h);
        // Per block: alpha-weighted r, g, b, then alpha, then pixel count.
        let mut sums = vec![[0u64; 5]; cols];
        for y in row..band_end {
            let line = &src.rgba[y as usize * stride..];
            for x in area.x..area.x + area.w {
                let p = &line[x as usize * 4..x as usize * 4 + 4];
                let s = &mut sums[(cell(x, ox) - first_col) as usize];
                let a = p[3] as u64;
                s[0] += p[0] as u64 * a;
                s[1] += p[1] as u64 * a;
                s[2] += p[2] as u64 * a;
                s[3] += a;
                s[4] += 1;
            }
        }
        let means: Vec<[u8; 4]> = sums
            .iter()
            .map(|s| {
                let colour = |c: u64| {
                    if s[3] == 0 {
                        0
                    } else {
                        (c as f64 / s[3] as f64).round() as u8
                    }
                };
                let alpha = (s[3] as f64 / s[4].max(1) as f64).round() as u8;
                [colour(s[0]), colour(s[1]), colour(s[2]), alpha]
            })
            .collect();
        for y in row..band_end {
            let start = (y - area.y) as usize * area.w as usize * 4;
            for x in area.x..area.x + area.w {
                let at = start + (x - area.x) as usize * 4;
                out[at..at + 4].copy_from_slice(&means[(cell(x, ox) - first_col) as usize]);
            }
        }
        row = band_end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture whose pixel at (x, y) is `f(x, y)`.
    fn picture(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Picture {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&f(x, y));
            }
        }
        Picture {
            width: w,
            height: h,
            rgba,
        }
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn block_size_is_a_fortieth_but_at_least_twelve() {
        assert_eq!(block_size(800), 20);
        assert_eq!(block_size(2880), 72);
        assert_eq!(block_size(100), 12);
        assert_eq!(block_size(0), 12);
    }

    #[test]
    fn pixel_bounds_round_and_clamp() {
        assert_eq!(
            pixel_bounds(rect(10.4, 9.6, 20.2, 5.0), 100, 100),
            Some(PixelRect {
                x: 10,
                y: 10,
                w: 21,
                h: 5
            })
        );
        assert_eq!(
            pixel_bounds(rect(-20.0, 90.0, 50.0, 50.0), 100, 100),
            Some(PixelRect {
                x: 0,
                y: 90,
                w: 30,
                h: 10
            })
        );
        assert_eq!(pixel_bounds(rect(200.0, 0.0, 10.0, 10.0), 100, 100), None);
        assert_eq!(pixel_bounds(rect(5.0, 5.0, 0.2, 10.0), 100, 100), None);
    }

    #[test]
    fn blocks_are_means_aligned_to_the_rect() {
        // Columns alternate 0 and 200: every 2-wide block averages to 100.
        let src = picture(10, 4, |x, _| {
            let v = if x % 2 == 0 { 0 } else { 200 };
            [v, v, v, 255]
        });
        let out = pixelate(&src, rect(2.0, 0.0, 6.0, 4.0), 2);
        assert_eq!(out.len(), 6 * 4 * 4);
        assert!(out.chunks(4).all(|p| p == [100, 100, 100, 255]));
        // Starting at an odd column puts 200 first in every block, but the
        // mean is the same.
        let out = pixelate(&src, rect(1.0, 0.0, 4.0, 4.0), 2);
        assert!(out.chunks(4).all(|p| p == [100, 100, 100, 255]));
    }

    #[test]
    fn partial_blocks_average_what_they_cover() {
        // 0..5 across; 4-wide blocks from x = 0 cover 0..4 and then just 4.
        let src = picture(5, 1, |x, _| [x as u8 * 10, 0, 0, 255]);
        let out = pixelate(&src, rect(0.0, 0.0, 5.0, 1.0), 4);
        let reds: Vec<u8> = out.chunks(4).map(|p| p[0]).collect();
        assert_eq!(reds, vec![15, 15, 15, 15, 40]);
    }

    #[test]
    fn blocks_stay_put_when_the_rect_runs_off_the_picture() {
        let src = picture(6, 1, |x, _| [x as u8 * 10, 0, 0, 255]);
        // Blocks of 4 from x = -2: the first covers -2..2, so only 0 and 1.
        let out = pixelate(&src, rect(-2.0, 0.0, 8.0, 1.0), 4);
        let reds: Vec<u8> = out.chunks(4).map(|p| p[0]).collect();
        assert_eq!(reds, vec![5, 5, 35, 35, 35, 35]);
    }

    #[test]
    fn clear_pixels_do_not_darken_a_block() {
        let src = picture(2, 1, |x, _| if x == 0 { [200, 0, 0, 255] } else { [0; 4] });
        let out = pixelate(&src, rect(0.0, 0.0, 2.0, 1.0), 2);
        assert_eq!(&out[..4], &[200, 0, 0, 128]);
    }

    #[test]
    fn a_rect_off_the_picture_is_empty() {
        let src = picture(4, 4, |_, _| [1, 2, 3, 255]);
        assert!(pixelate(&src, rect(10.0, 10.0, 5.0, 5.0), 12).is_empty());
        assert!(pixelate(&src, rect(1.0, 1.0, 0.0, 3.0), 12).is_empty());
    }
}
