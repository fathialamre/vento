//! The renderer: flattens the picture, the crop, the mosaics, the shapes and
//! the background into pixels. The window's view and the saved file are
//! drawn by the same code from the same document, so what is saved is what
//! the window showed.
//!
//! Order: the (cropped) picture, then every Blur's mosaic, computed from the
//! original pixels, then the other shapes in document order, clipped to the
//! picture; then that picture goes onto the background frame with its
//! rounded corners and shadow. A mosaic ignores its shape's opacity, so a
//! blurred area never lets the picture through. Lengths are reference units
//! of the original picture (1 unit = long side / 1000 px), also after a
//! crop.

use tiny_skia::{
    BlendMode, Color, ColorU8, FillRule, FilterQuality, GradientStop, IntSize, LineCap, LineJoin,
    LinearGradient, Mask, Paint, Path, PathBuilder, Pattern, Pixmap, PixmapPaint, PixmapRef, Point,
    Rect as SkRect, SpreadMode, Stroke, StrokeDash, Transform,
};

use super::Picture;
use super::background::{self, Background, Fill, Frame, MAX_FRAME_PIXELS, Shadow};
use super::brush;
use super::color::{Rgba, text_on};
use super::doc::Document;
use super::mosaic::{self, PixelRect};
use super::shape::{Rect, STEP_RADIUS, Shape, ShapeKind};
use super::text::{
    LABEL_PAD_X, LABEL_PAD_Y, LABEL_RADIUS, LABEL_SIZE, STEP_NUMBER_SIZE, TextFont, TextLayout,
};
use super::units::unit_px;

/// Corner radius of a Box outline, in reference units.
pub const BOX_RADIUS: f32 = 4.0;
/// Shortest arrow head stroke, in reference units; it grows to five line
/// widths for thick arrows.
pub const ARROW_HEAD: f32 = 14.0;
/// Width of the white ring round a step badge, in reference units.
pub const STEP_RING: f32 = 2.0;

/// Why [`Renderer::export`] made no picture. It never hands back pixels
/// without the crop, mosaics and shapes applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ExportError {
    /// The frame would be larger than [`MAX_FRAME_PIXELS`] even without
    /// padding.
    #[error("the picture is too large to save ({pixels} pixels)")]
    TooLarge {
        /// Pixels the frame would have.
        pixels: u64,
    },
    /// The picture could not be drawn: it has no pixels, its bytes do not
    /// match its size, or memory for the drawing could not be had.
    #[error("the picture could not be drawn")]
    Render,
}

/// Where the picture sits in what the renderer draws, in picture pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// The frame; without a background it is the cropped picture itself.
    pub frame: Frame,
    /// The part of the original picture that is shown.
    pub crop: PixelRect,
}

/// What a cached mosaic was made from: its whole-pixel area and the
/// rounded top-left its blocks start at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TileKey {
    /// The pixels the mosaic covers.
    area: PixelRect,
    /// The rectangle's rounded top-left, where the block grid starts.
    origin: (i64, i64),
}

/// What a cached view frame was painted for: the background, the view
/// size, where the picture sits (as bits of its edges) and the unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct FrameKey {
    /// The background painted.
    bg: Background,
    /// View width and height.
    size: (u32, u32),
    /// Left, top, width and height of the picture, as `f32` bits.
    at: [u32; 4],
    /// View pixels per reference unit, as `f32` bits.
    unit: u32,
}

/// Draws a document over one picture, for the window and for saving.
pub struct Renderer {
    /// The original picture; never changed.
    picture: Picture,
    /// The picture scaled for the view, premultiplied, with its scale.
    base_cache: Option<(f32, Pixmap)>,
    /// Full-resolution mosaics of the Blur shapes the last view drew.
    mosaic_cache: Vec<(TileKey, Pixmap)>,
    /// The last view's background frame (fill and shadow, no picture).
    frame_cache: Option<(FrameKey, Pixmap)>,
}

impl Renderer {
    /// A renderer for `picture`, which it keeps unchanged.
    pub fn new(picture: Picture) -> Renderer {
        Renderer {
            picture,
            base_cache: None,
            mosaic_cache: Vec::new(),
            frame_cache: None,
        }
    }

    /// The original picture, as it was decoded: no crop, shape or mosaic in
    /// it. The eyedropper reads its colours here.
    pub fn picture(&self) -> &Picture {
        &self.picture
    }

    /// Picture pixels in one reference unit of the original picture.
    fn unit(&self) -> f32 {
        unit_px(self.picture.long_side())
    }

    /// Whether the picture has pixels and the right number of bytes.
    fn usable(&self) -> bool {
        let p = &self.picture;
        p.width > 0 && p.height > 0 && p.rgba.len() == p.width as usize * p.height as usize * 4
    }

    /// Where the picture sits for `doc`: its crop and the frame round it.
    pub fn placement(&self, doc: &Document) -> Placement {
        let crop = crop_area(doc.crop(), self.picture.width, self.picture.height);
        let frame = background::layout_with_unit(crop.w, crop.h, doc.background(), self.unit());
        Placement { frame, crop }
    }

    /// The finished picture at full resolution: the crop applied, the
    /// mosaics and shapes drawn, then the background frame if there is one.
    /// It depends only on the picture and the document, never on what the
    /// view drew before. Without a background, pixels nothing was drawn
    /// over come out exactly as they went in. It fails rather than give
    /// back anything less than the finished picture.
    pub fn export(&self, doc: &Document, font: Option<&TextFont>) -> Result<Picture, ExportError> {
        let place = self.placement(doc);
        let pixels = place.frame.width as u64 * place.frame.height as u64;
        if pixels > MAX_FRAME_PIXELS {
            return Err(ExportError::TooLarge { pixels });
        }
        if !self.usable() {
            return Err(ExportError::Render);
        }
        self.try_export(doc, font, place).ok_or(ExportError::Render)
    }

    /// [`Renderer::export`] for a checked picture and frame, `None` when a
    /// pixmap cannot be made.
    fn try_export(
        &self,
        doc: &Document,
        font: Option<&TextFont>,
        place: Placement,
    ) -> Option<Picture> {
        let unit = self.unit();
        let c = place.crop;
        let src = &self.picture;
        let mut rgba = crop_rgba(src, c);
        let block = mosaic::block_size(src.long_side());
        for rect in blurs(doc) {
            if let Some(area) = mosaic::pixel_bounds(rect, src.width, src.height) {
                paste(&mut rgba, c, &mosaic::pixelate(src, rect, block), area);
            }
        }
        let pieces = pieces(doc, font, unit);
        if !pieces.is_empty() {
            // Shapes go onto a clear layer that is then laid over the
            // straight pixels, so untouched pixels keep their exact values.
            let mut layer = Pixmap::new(c.w, c.h)?;
            let ts = Transform::from_translate(-(c.x as f32), -(c.y as f32));
            for p in &pieces {
                draw_piece(&mut layer, p, ts, 1.0);
            }
            blend_over_straight(&mut rgba, &layer);
        }
        let picture = Picture {
            width: c.w,
            height: c.h,
            rgba,
        };
        let Some(bg) = doc.background() else {
            return Some(picture);
        };
        let f = place.frame;
        let mut frame = Pixmap::new(f.width, f.height)?;
        let at = SkRect::from_xywh(f.pic_x as f32, f.pic_y as f32, c.w as f32, c.h as f32)?;
        paint_frame(&mut frame, bg, at, unit);
        let pic = to_pixmap(&picture)?;
        place_picture(&mut frame, pic.as_ref(), at, bg.corners as f32 * unit);
        Some(from_pixmap(frame))
    }

    /// The same picture as [`Renderer::export`] at `scale` (0 < scale <= 1;
    /// anything else counts as 1) for the window. Its size is the frame's
    /// times `scale`, rounded. Every length is multiplied by `scale`; the
    /// mosaics are the export's full-resolution blocks scaled down. The
    /// scaled picture is kept for the next call with the same scale. `None`
    /// when the picture has no usable pixels, the view would be larger than
    /// [`MAX_FRAME_PIXELS`] or memory for it could not be had.
    pub fn view(&mut self, doc: &Document, font: Option<&TextFont>, scale: f32) -> Option<Picture> {
        if !self.usable() {
            return None;
        }
        self.try_view(doc, font, view_scale(scale))
    }

    /// [`Renderer::view`] for a checked scale, `None` when a pixmap cannot
    /// be made.
    fn try_view(&mut self, doc: &Document, font: Option<&TextFont>, s: f32) -> Option<Picture> {
        let place = self.placement(doc);
        let unit = self.unit();
        let (c, f) = (place.crop, place.frame);
        let size = |v: u32| ((v as f32 * s).round() as u32).max(1);
        let (vw, vh) = (size(f.width), size(f.height));
        if vw as u64 * vh as u64 > MAX_FRAME_PIXELS {
            return None;
        }
        let bg = doc.background();
        // Without a background the picture is the whole view.
        let (pw, ph) = if bg.is_some() {
            (size(c.w), size(c.h))
        } else {
            (vw, vh)
        };
        let mut pic = Pixmap::new(pw, ph)?;
        // Picture pixels to view-picture pixels.
        let ts = Transform::from_translate(-(c.x as f32), -(c.y as f32)).post_scale(s, s);
        let quality = if s == 1.0 {
            FilterQuality::Nearest
        } else {
            FilterQuality::Bilinear
        };
        let (w, h) = (self.picture.width as f32, self.picture.height as f32);
        {
            let base = self.base(s)?;
            let from_base =
                Transform::from_scale(w / base.width() as f32, h / base.height() as f32)
                    .post_concat(ts);
            let paint = Paint {
                shader: Pattern::new(base.as_ref(), SpreadMode::Pad, quality, 1.0, from_base),
                anti_alias: false,
                ..Paint::default()
            };
            // Padded at the edges, so a fraction of a pixel left over by
            // rounding the size is never see-through.
            pic.fill_rect(
                SkRect::from_xywh(0.0, 0.0, pw as f32, ph as f32)?,
                &paint,
                Transform::identity(),
                None,
            );
        }
        self.update_mosaics(doc);
        for (key, tile) in &self.mosaic_cache {
            let a = key.area;
            let paint = Paint {
                shader: Pattern::new(
                    tile.as_ref(),
                    SpreadMode::Pad,
                    quality,
                    1.0,
                    Transform::from_translate(a.x as f32, a.y as f32),
                ),
                // Replaces the picture under it, as the export's paste
                // does, so a see-through block never shows the original.
                blend_mode: BlendMode::Source,
                ..Paint::default()
            };
            if let Some(r) = SkRect::from_xywh(a.x as f32, a.y as f32, a.w as f32, a.h as f32) {
                pic.fill_rect(r, &paint, ts, None);
            }
        }
        for p in &pieces(doc, font, unit) {
            draw_piece(&mut pic, p, ts, s);
        }
        let Some(bg) = bg else {
            return Some(from_pixmap(pic));
        };
        let at = SkRect::from_xywh(
            f.pic_x as f32 * s,
            f.pic_y as f32 * s,
            c.w as f32 * s,
            c.h as f32 * s,
        )?;
        let key = FrameKey {
            bg: *bg,
            size: (vw, vh),
            at: [at.left(), at.top(), at.width(), at.height()].map(f32::to_bits),
            unit: (unit * s).to_bits(),
        };
        if !matches!(&self.frame_cache, Some((k, _)) if *k == key) {
            let mut painted = Pixmap::new(vw, vh)?;
            paint_frame(&mut painted, bg, at, unit * s);
            self.frame_cache = Some((key, painted));
        }
        let mut frame = self.frame_cache.as_ref()?.1.clone();
        place_picture(&mut frame, pic.as_ref(), at, bg.corners as f32 * unit * s);
        Some(from_pixmap(frame))
    }

    /// The picture scaled by `s`, premultiplied, made once per scale.
    fn base(&mut self, s: f32) -> Option<&Pixmap> {
        if !matches!(&self.base_cache, Some((k, _)) if *k == s) {
            self.base_cache = Some((s, downscale(&self.picture, s)?));
        }
        self.base_cache.as_ref().map(|(_, p)| p)
    }

    /// Makes the mosaic cache hold exactly the document's Blur shapes, in
    /// order, reusing the mosaics whose rectangles did not change.
    fn update_mosaics(&mut self, doc: &Document) {
        let src = &self.picture;
        let block = mosaic::block_size(src.long_side());
        let mut next = Vec::new();
        for rect in blurs(doc) {
            let Some(area) = mosaic::pixel_bounds(rect, src.width, src.height) else {
                continue;
            };
            let key = TileKey {
                area,
                origin: (rect.x.round() as i64, rect.y.round() as i64),
            };
            if let Some(i) = self.mosaic_cache.iter().position(|(k, _)| *k == key) {
                next.push(self.mosaic_cache.swap_remove(i));
                continue;
            }
            let tile = Picture {
                width: area.w,
                height: area.h,
                rgba: mosaic::pixelate(src, rect, block),
            };
            if let Some(pixmap) = to_pixmap(&tile) {
                next.push((key, pixmap));
            }
        }
        self.mosaic_cache = next;
    }
}

/// `scale` held to what [`Renderer::view`] accepts: 0 < scale <= 1, with
/// anything else (zero, negative, not a number) counting as 1.
fn view_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale.min(1.0)
    } else {
        1.0
    }
}

/// Maps a picture point to a view pixel position. `frame_origin` is where
/// the picture's top-left sits in the frame ([`Frame::pic_x`] and `pic_y`)
/// and `crop_origin` the top-left of the crop in the picture (both from
/// [`Renderer::placement`]); `scale` is the one passed to [`Renderer::view`].
pub fn to_view(
    scale: f32,
    frame_origin: (u32, u32),
    crop_origin: (u32, u32),
    p: (f32, f32),
) -> (f32, f32) {
    let s = view_scale(scale);
    (
        (p.0 - crop_origin.0 as f32 + frame_origin.0 as f32) * s,
        (p.1 - crop_origin.1 as f32 + frame_origin.1 as f32) * s,
    )
}

/// Maps a view pixel position back to a picture point; the inverse of
/// [`to_view`] with the same arguments.
pub fn from_view(
    scale: f32,
    frame_origin: (u32, u32),
    crop_origin: (u32, u32),
    v: (f32, f32),
) -> (f32, f32) {
    let s = view_scale(scale);
    (
        v.0 / s - frame_origin.0 as f32 + crop_origin.0 as f32,
        v.1 / s - frame_origin.1 as f32 + crop_origin.1 as f32,
    )
}

/// The whole pixels a crop keeps: its edges rounded and held to the
/// picture. No crop, or one that rounds to nothing, keeps everything.
fn crop_area(crop: Option<Rect>, width: u32, height: u32) -> PixelRect {
    crop.and_then(|r| mosaic::pixel_bounds(r, width, height))
        .unwrap_or(PixelRect {
            x: 0,
            y: 0,
            w: width,
            h: height,
        })
}

/// The rectangles of the document's Blur shapes, in order.
fn blurs(doc: &Document) -> impl Iterator<Item = Rect> + '_ {
    doc.shapes().iter().filter_map(|s| match s.kind {
        ShapeKind::Blur { rect } => Some(rect),
        _ => None,
    })
}

/// The straight RGBA of the part `c` of `src`.
fn crop_rgba(src: &Picture, c: PixelRect) -> Vec<u8> {
    let stride = src.width as usize * 4;
    let mut out = Vec::with_capacity(c.w as usize * c.h as usize * 4);
    for y in c.y..c.y + c.h {
        let start = y as usize * stride + c.x as usize * 4;
        out.extend_from_slice(&src.rgba[start..start + c.w as usize * 4]);
    }
    out
}

/// Copies the mosaic `tile`, which covers `area` of the picture, into the
/// cropped pixels `rgba`, which cover `crop`; only the overlap is copied.
fn paste(rgba: &mut [u8], crop: PixelRect, tile: &[u8], area: PixelRect) {
    let x0 = area.x.max(crop.x);
    let x1 = (area.x + area.w).min(crop.x + crop.w);
    let y0 = area.y.max(crop.y);
    let y1 = (area.y + area.h).min(crop.y + crop.h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let len = (x1 - x0) as usize * 4;
    for y in y0..y1 {
        let from = ((y - area.y) as usize * area.w as usize + (x0 - area.x) as usize) * 4;
        let to = ((y - crop.y) as usize * crop.w as usize + (x0 - crop.x) as usize) * 4;
        rgba[to..to + len].copy_from_slice(&tile[from..from + len]);
    }
}

/// Lays the premultiplied `layer` over the straight pixels `rgba` (same
/// size) with source-over. Pixels the layer leaves clear are not touched.
fn blend_over_straight(rgba: &mut [u8], layer: &Pixmap) {
    for (d, l) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(layer.pixels()) {
        let la = l.alpha();
        if la == 0 {
            continue;
        }
        if la == 255 {
            *d = [l.red(), l.green(), l.blue(), 255];
            continue;
        }
        let la = la as f32 / 255.0;
        let da = d[3] as f32 / 255.0;
        let keep = da * (1.0 - la);
        let out_a = la + keep;
        let src = [l.red(), l.green(), l.blue()];
        for i in 0..3 {
            let premul = src[i] as f32 / 255.0 + d[i] as f32 / 255.0 * keep;
            d[i] = (premul / out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
        d[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }
}

/// A straight-RGBA picture as a premultiplied pixmap.
fn to_pixmap(p: &Picture) -> Option<Pixmap> {
    let mut data = Vec::with_capacity(p.rgba.len());
    for px in p.rgba.as_chunks::<4>().0 {
        let c = ColorU8::from_rgba(px[0], px[1], px[2], px[3]).premultiply();
        data.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Pixmap::from_vec(data, IntSize::from_wh(p.width, p.height)?)
}

/// A premultiplied pixmap as a straight-RGBA picture.
fn from_pixmap(p: Pixmap) -> Picture {
    Picture {
        width: p.width(),
        height: p.height(),
        rgba: p.take_demultiplied(),
    }
}

/// For squeezing `len` pixels into `out`: per output pixel, the first
/// source pixel and the share of each source pixel from there on, by how
/// much of it the output pixel covers.
fn area_weights(len: u32, out: u32) -> Vec<(usize, Vec<f32>)> {
    let ratio = len as f64 / out as f64;
    (0..out)
        .map(|i| {
            let (a, b) = (i as f64 * ratio, (i + 1) as f64 * ratio);
            let first = a.floor() as usize;
            let last = (b.ceil() as usize).min(len as usize);
            let weights = (first..last)
                .map(|j| (((j + 1) as f64).min(b) - (j as f64).max(a)) / ratio)
                .map(|w| w as f32)
                .collect();
            (first, weights)
        })
        .collect()
}

/// `src` scaled by `s` (<= 1) to `round(size * s)`, each new pixel the
/// mean of the area it covers, premultiplied so clear pixels do not bleed
/// their colour.
fn downscale(src: &Picture, s: f32) -> Option<Pixmap> {
    let bw = ((src.width as f32 * s).round() as u32).clamp(1, src.width);
    let bh = ((src.height as f32 * s).round() as u32).clamp(1, src.height);
    if (bw, bh) == (src.width, src.height) {
        return to_pixmap(src);
    }
    let cols = area_weights(src.width, bw);
    let rows = area_weights(src.height, bh);
    let (w, bw_us) = (src.width as usize, bw as usize);
    // Rows squeezed sideways, premultiplied, 0..=255.
    let mut wide = vec![0f32; src.height as usize * bw_us * 4];
    let mut line = vec![0f32; w * 4];
    for y in 0..src.height as usize {
        for (x, px) in src.rgba[y * w * 4..(y + 1) * w * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
        {
            let a = px[3] as f32 / 255.0;
            line[x * 4] = px[0] as f32 * a;
            line[x * 4 + 1] = px[1] as f32 * a;
            line[x * 4 + 2] = px[2] as f32 * a;
            line[x * 4 + 3] = px[3] as f32;
        }
        let out = &mut wide[y * bw_us * 4..(y + 1) * bw_us * 4];
        for (ox, (first, weights)) in cols.iter().enumerate() {
            let mut acc = [0f32; 4];
            for (k, wt) in weights.iter().enumerate() {
                let p = &line[(first + k) * 4..(first + k) * 4 + 4];
                for c in 0..4 {
                    acc[c] += p[c] * wt;
                }
            }
            out[ox * 4..ox * 4 + 4].copy_from_slice(&acc);
        }
    }
    let mut pixmap = Pixmap::new(bw, bh)?;
    let data = pixmap.data_mut();
    for (oy, (first, weights)) in rows.iter().enumerate() {
        for ox in 0..bw_us {
            let mut acc = [0f32; 4];
            for (k, wt) in weights.iter().enumerate() {
                let at = ((first + k) * bw_us + ox) * 4;
                for c in 0..4 {
                    acc[c] += wide[at + c] * wt;
                }
            }
            let a = acc[3].round().clamp(0.0, 255.0);
            let at = (oy * bw_us + ox) * 4;
            for c in 0..3 {
                // Premultiplied colour never exceeds alpha.
                data[at + c] = acc[c].round().clamp(0.0, a) as u8;
            }
            data[at + 3] = a as u8;
        }
    }
    Some(pixmap)
}

/// One shape ready to draw: what to stroke and fill, and how the result is
/// laid onto the picture.
struct Piece {
    /// Strokes and fills, in picture pixels, drawn in order.
    ops: Vec<Op>,
    /// Opacity of the whole shape, 0..=1.
    alpha: f32,
    /// Glow radii in picture pixels, drawn under the shape in its colour.
    glow: Option<[f32; 2]>,
    /// The shape's colour, opaque.
    color: Color,
}

/// A single stroke or fill.
enum Op {
    /// Stroke a path in a colour.
    Stroke(Path, Stroke, Color),
    /// Fill a path in a colour.
    Fill(Path, Color),
}

impl Op {
    /// The area the op can touch, in picture pixels.
    fn bounds(&self) -> SkRect {
        match self {
            Op::Stroke(path, stroke, _) => {
                let b = path.bounds();
                let half = stroke.width / 2.0;
                SkRect::from_ltrb(
                    b.left() - half,
                    b.top() - half,
                    b.right() + half,
                    b.bottom() + half,
                )
                .unwrap_or(b)
            }
            Op::Fill(path, _) => path.bounds(),
        }
    }
}

/// An opaque tiny-skia colour.
fn opaque(c: Rgba) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, 255)
}

/// A solid paint, anti-aliased.
fn solid(color: Color) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    paint
}

/// A stroke `width` wide with the given ends and round joins.
fn stroke(width: f32, cap: LineCap) -> Stroke {
    Stroke {
        width,
        line_cap: cap,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

/// A path through `points`.
fn polyline(points: &[(f32, f32)]) -> Option<Path> {
    let (first, rest) = points.split_first()?;
    let mut pb = PathBuilder::new();
    pb.move_to(first.0, first.1);
    for p in rest {
        pb.line_to(p.0, p.1);
    }
    pb.finish()
}

/// A rectangle with corners of radius `r` (held to half the shorter side).
fn round_rect(r: SkRect, radius: f32) -> Option<Path> {
    let radius = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    if radius.is_nan() || radius <= 0.0 {
        return Some(PathBuilder::from_rect(r));
    }
    // Control-point distance for a quarter circle drawn as one cubic.
    let k = radius * 0.552_284_8;
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let mut pb = PathBuilder::new();
    pb.move_to(l + radius, t);
    pb.line_to(rt - radius, t);
    pb.cubic_to(rt - radius + k, t, rt, t + radius - k, rt, t + radius);
    pb.line_to(rt, b - radius);
    pb.cubic_to(rt, b - radius + k, rt - radius + k, b, rt - radius, b);
    pb.line_to(l + radius, b);
    pb.cubic_to(l + radius - k, b, l, b - radius + k, l, b - radius);
    pb.line_to(l, t + radius);
    pb.cubic_to(l, t + radius - k, l + radius - k, t, l + radius, t);
    pb.close();
    pb.finish()
}

/// A tiny-skia rectangle from a shape rectangle.
fn sk_rect(r: Rect) -> Option<SkRect> {
    let r = r.normalized();
    SkRect::from_xywh(r.x, r.y, r.w, r.h)
}

/// The glyphs of `layout` at `size_px` as one path, the layout's top-left
/// corner at `(x, y)`; `None` when no glyph has ink.
fn glyph_path(font: &TextFont, layout: &TextLayout, size_px: f32, x: f32, y: f32) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for g in &layout.glyphs {
        let placed = font
            .outline(g.id, size_px)
            .and_then(|p| p.transform(Transform::from_translate(x + g.x, y + g.y)));
        if let Some(p) = placed {
            pb.push_path(&p);
        }
    }
    pb.finish()
}

/// How `shape` of `doc` is drawn when one reference unit is `unit` picture
/// pixels, or `None` when it draws nothing here: Blur shapes (drawn before
/// every other shape), Text and Step shapes without a font, empty Text,
/// and shapes with no usable geometry.
fn piece(doc: &Document, shape: &Shape, font: Option<&TextFont>, unit: f32) -> Option<Piece> {
    let style = shape.style.clamped();
    let color = opaque(style.color);
    let ink = opaque(text_on(style.color));
    let w = style.width_px(unit);
    if !(w > 0.0 && w.is_finite()) {
        return None;
    }
    let mut alpha = style.opacity as f32 / 100.0;
    let mut glow = None;
    let line = stroke(w, LineCap::Round);
    let ops = match &shape.kind {
        ShapeKind::Stroke { brush, points } => {
            let look = brush::look(*brush, w, unit);
            alpha *= look.alpha;
            glow = look.glow;
            let points = brush::smooth(points);
            if let [only] = points.as_slice() {
                vec![Op::Fill(
                    PathBuilder::from_circle(only.0, only.1, look.width / 2.0)?,
                    color,
                )]
            } else {
                let mut st = stroke(look.width, look.cap);
                st.dash = look
                    .dash
                    .and_then(|[on, off]| StrokeDash::new(vec![on, off], 0.0));
                vec![Op::Stroke(polyline(&points)?, st, color)]
            }
        }
        ShapeKind::Line { from, to } => vec![Op::Stroke(polyline(&[*from, *to])?, line, color)],
        ShapeKind::Arrow { from, to } => {
            let mut pb = PathBuilder::new();
            pb.move_to(from.0, from.1);
            pb.line_to(to.0, to.1);
            let (dx, dy) = (from.0 - to.0, from.1 - to.1);
            let len = dx.hypot(dy);
            if len > 0.0 {
                // Two strokes back from the tip, 30 degrees either side of
                // the shaft, in the same path so they never double up.
                let head = (ARROW_HEAD * unit).max(5.0 * w);
                let (ux, uy) = (dx / len, dy / len);
                let (sin, cos) = 30f32.to_radians().sin_cos();
                let wing = |sign: f32| {
                    (
                        to.0 + head * (ux * cos - sign * uy * sin),
                        to.1 + head * (sign * ux * sin + uy * cos),
                    )
                };
                let (a, b) = (wing(1.0), wing(-1.0));
                pb.move_to(a.0, a.1);
                pb.line_to(to.0, to.1);
                pb.line_to(b.0, b.1);
            }
            vec![Op::Stroke(pb.finish()?, line, color)]
        }
        ShapeKind::Box { rect } => vec![Op::Stroke(
            round_rect(sk_rect(*rect)?, BOX_RADIUS * unit)?,
            line,
            color,
        )],
        ShapeKind::Circle { rect } => vec![Op::Stroke(
            PathBuilder::from_oval(sk_rect(*rect)?)?,
            line,
            color,
        )],
        ShapeKind::Step { at } => {
            let font = font?;
            // A white disc under a smaller one in the colour leaves the ring.
            let mut ops = vec![
                Op::Fill(
                    PathBuilder::from_circle(at.0, at.1, STEP_RADIUS * unit)?,
                    Color::WHITE,
                ),
                Op::Fill(
                    PathBuilder::from_circle(at.0, at.1, (STEP_RADIUS - STEP_RING) * unit)?,
                    color,
                ),
            ];
            // The number's ink centred on the badge.
            let size = STEP_NUMBER_SIZE * unit;
            let number = doc
                .step_number(shape.id)
                .map(|n| font.layout(&n.to_string(), size))
                .and_then(|l| glyph_path(font, &l, size, 0.0, 0.0))
                .and_then(|p| {
                    let b = p.bounds();
                    let (cx, cy) = ((b.left() + b.right()) / 2.0, (b.top() + b.bottom()) / 2.0);
                    p.transform(Transform::from_translate(at.0 - cx, at.1 - cy))
                });
            if let Some(number) = number {
                ops.push(Op::Fill(number, ink));
            }
            ops
        }
        ShapeKind::Text { at, text } => {
            let font = font?;
            if text.is_empty() {
                return None;
            }
            let size = LABEL_SIZE * unit;
            let layout = font.layout(text, size);
            let (pad_x, pad_y) = (LABEL_PAD_X * unit, LABEL_PAD_Y * unit);
            let label = SkRect::from_xywh(
                at.0,
                at.1,
                layout.width + 2.0 * pad_x,
                layout.height + 2.0 * pad_y,
            )?;
            let mut ops = vec![Op::Fill(round_rect(label, LABEL_RADIUS * unit)?, color)];
            if let Some(glyphs) = glyph_path(font, &layout, size, at.0 + pad_x, at.1 + pad_y) {
                ops.push(Op::Fill(glyphs, ink));
            }
            ops
        }
        ShapeKind::Blur { .. } => return None,
    };
    Some(Piece {
        ops,
        alpha,
        glow,
        color,
    })
}

/// The drawable shapes of `doc` in document order: everything but the
/// Blurs, and Text and Steps only with a font.
fn pieces(doc: &Document, font: Option<&TextFont>, unit: f32) -> Vec<Piece> {
    doc.shapes()
        .iter()
        .filter_map(|shape| piece(doc, shape, font, unit))
        .collect()
}

/// Draws one op with `ts`, in `color` instead of its own when given.
fn draw_op(target: &mut Pixmap, op: &Op, ts: Transform, color: Option<Color>) {
    match op {
        Op::Stroke(path, st, c) => {
            target.stroke_path(path, &solid(color.unwrap_or(*c)), st, ts, None)
        }
        Op::Fill(path, c) => target.fill_path(
            path,
            &solid(color.unwrap_or(*c)),
            FillRule::Winding,
            ts,
            None,
        ),
    }
}

/// Draws a piece onto `target`; `ts` maps picture pixels to target pixels
/// and `s` is its scale (for the glow, which is not a path). An opaque
/// piece without a glow goes straight on; any other is drawn opaque into a
/// layer of its own (glow first), which is then laid on at the piece's
/// opacity, so parts of one shape that overlap never darken.
fn draw_piece(target: &mut Pixmap, p: &Piece, ts: Transform, s: f32) {
    if p.alpha >= 1.0 && p.glow.is_none() {
        for op in &p.ops {
            draw_op(target, op, ts, None);
        }
        return;
    }
    // A glow reaches about three standard deviations (half its radius).
    let reach = p.glow.map_or(0.0, |g| g[0].max(g[1]) * 1.5) + 1.0;
    let Some(bounds) = p.ops.iter().map(Op::bounds).reduce(|a, b| {
        SkRect::from_ltrb(
            a.left().min(b.left()),
            a.top().min(b.top()),
            a.right().max(b.right()),
            a.bottom().max(b.bottom()),
        )
        .unwrap_or(a)
    }) else {
        return;
    };
    let mut corners = [
        Point::from_xy(bounds.left() - reach, bounds.top() - reach),
        Point::from_xy(bounds.right() + reach, bounds.top() - reach),
        Point::from_xy(bounds.right() + reach, bounds.bottom() + reach),
        Point::from_xy(bounds.left() - reach, bounds.bottom() + reach),
    ];
    ts.map_points(&mut corners);
    let lo = |f: fn(&Point) -> f32| corners.iter().map(f).fold(f32::INFINITY, f32::min);
    let hi = |f: fn(&Point) -> f32| corners.iter().map(f).fold(f32::NEG_INFINITY, f32::max);
    let x0 = lo(|p| p.x).floor().max(0.0);
    let y0 = lo(|p| p.y).floor().max(0.0);
    let x1 = hi(|p| p.x).ceil().min(target.width() as f32);
    let y1 = hi(|p| p.y).ceil().min(target.height() as f32);
    if !(x1 > x0 && y1 > y0) {
        return;
    }
    let Some(mut layer) = Pixmap::new((x1 - x0) as u32, (y1 - y0) as u32) else {
        return;
    };
    let lts = ts.post_translate(-x0, -y0);
    if let Some(radii) = p.glow {
        draw_glow(&mut layer, p, lts, radii.map(|r| r * s));
    }
    for op in &p.ops {
        draw_op(&mut layer, op, lts, None);
    }
    let paint = PixmapPaint {
        opacity: p.alpha,
        blend_mode: BlendMode::SourceOver,
        quality: FilterQuality::Nearest,
    };
    target.draw_pixmap(
        x0 as i32,
        y0 as i32,
        layer.as_ref(),
        &paint,
        Transform::identity(),
        None,
    );
}

/// Paints a piece's glows into its (clear) layer: its silhouette blurred
/// at each radius (in layer pixels), in its colour at
/// [`brush::NEON_GLOW_ALPHA`], one over the other.
fn draw_glow(layer: &mut Pixmap, p: &Piece, lts: Transform, radii: [f32; 2]) {
    let (w, h) = (layer.width() as usize, layer.height() as usize);
    let Some(mut shape) = Pixmap::new(w as u32, h as u32) else {
        return;
    };
    for op in &p.ops {
        draw_op(&mut shape, op, lts, Some(Color::WHITE));
    }
    let silhouette: Vec<f32> = shape
        .pixels()
        .iter()
        .map(|px| px.alpha() as f32 / 255.0)
        .collect();
    let mut total = vec![0f32; w * h];
    for r in radii {
        let mut a = silhouette.clone();
        blur(&mut a, w, h, r / 2.0);
        for (t, g) in total.iter_mut().zip(&a) {
            let g = g.clamp(0.0, 1.0) * brush::NEON_GLOW_ALPHA;
            *t += g * (1.0 - *t);
        }
    }
    let c = p.color;
    for (px, a) in layer
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(&total)
    {
        let a = a.clamp(0.0, 1.0);
        px[0] = (c.red() * a * 255.0).round() as u8;
        px[1] = (c.green() * a * 255.0).round() as u8;
        px[2] = (c.blue() * a * 255.0).round() as u8;
        px[3] = (a * 255.0).round() as u8;
    }
}

/// Paints the background frame: its fill over the whole pixmap, then the
/// picture's shadow round `at` (where the picture goes). `unit` is target
/// pixels per reference unit.
fn paint_frame(frame: &mut Pixmap, bg: &Background, at: SkRect, unit: f32) {
    paint_fill(frame, &bg.fill());
    paint_shadow(frame, at, bg.corners as f32 * unit, bg.shadow, unit);
}

/// A `w` by `h` picture of `fill` alone, painted as it is behind a picture
/// (the panel's preset tiles), with corners of `radius` pixels left
/// transparent: the software renderer cannot clip an image to a rounded
/// rectangle. `None` when `w` or `h` is zero or memory for it cannot be had.
pub fn fill_swatch(fill: &Fill, w: u32, h: u32, radius: f32) -> Option<Picture> {
    let mut swatch = Pixmap::new(w, h)?;
    paint_fill(&mut swatch, fill);
    let whole = SkRect::from_xywh(0.0, 0.0, w as f32, h as f32)?;
    let mut mask = Mask::new(w, h)?;
    mask.fill_path(
        &round_rect(whole, radius)?,
        FillRule::Winding,
        true,
        Transform::identity(),
    );
    swatch.apply_mask(&mask);
    Some(from_pixmap(swatch))
}

/// Paints `fill` over the whole (opaque) pixmap.
fn paint_fill(frame: &mut Pixmap, fill: &Fill) {
    let (w, h) = (frame.width() as f32, frame.height() as f32);
    let Some(whole) = SkRect::from_xywh(0.0, 0.0, w, h) else {
        return;
    };
    match fill {
        Fill::Linear { stops } => {
            // CSS `linear-gradient(135deg, ...)`: the line runs through the
            // centre towards the bottom-right at 45 degrees, just long
            // enough, (W + H) / sqrt 2, that the corners get the end stops.
            let first = stops.first().map_or(Color::BLACK, |s| opaque(s.1));
            let (cx, cy, half) = (w / 2.0, h / 2.0, (w + h) / 4.0);
            let stops = stops
                .iter()
                .map(|&(pos, c)| GradientStop::new(pos, opaque(c)))
                .collect();
            match LinearGradient::new(
                Point::from_xy(cx - half, cy - half),
                Point::from_xy(cx + half, cy + half),
                stops,
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                Some(shader) => {
                    let paint = Paint {
                        shader,
                        anti_alias: false,
                        ..Paint::default()
                    };
                    frame.fill_rect(whole, &paint, Transform::identity(), None);
                }
                None => frame.fill(first),
            }
        }
        Fill::Mesh { base, blobs } => paint_mesh(frame, *base, blobs),
    }
}

/// Paints a mesh fill over the whole (opaque) frame: the base colour, then
/// each blob in order, a radial gradient from its colour at its centre
/// (`x` and `y` fractions of the frame) to clear at `fade` times the
/// frame's longer side. Worked out per pixel centre, which is much faster
/// than three gradient fills.
fn paint_mesh(frame: &mut Pixmap, base: Rgba, blobs: &[(f32, f32, Rgba, f32); 3]) {
    let w = frame.width() as usize;
    let (fw, fh) = (w as f32, frame.height() as f32);
    let blobs: Vec<(f32, f32, f32, [f32; 3])> = blobs
        .iter()
        .filter_map(|&(x, y, c, fade)| {
            let r = fade * fw.max(fh);
            (r > 0.0).then_some((x * fw, y * fh, 1.0 / r, [c.r, c.g, c.b].map(f32::from)))
        })
        .collect();
    let start = [base.r, base.g, base.b].map(f32::from);
    for (i, px) in frame
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let (x, y) = ((i % w) as f32 + 0.5, (i / w) as f32 + 0.5);
        let mut c = start;
        for (bx, by, inv_r, col) in &blobs {
            let (dx, dy) = (x - bx, y - by);
            let a = 1.0 - ((dx * dx + dy * dy).sqrt() * inv_r).min(1.0);
            if a > 0.0 {
                for k in 0..3 {
                    c[k] += (col[k] - c[k]) * a;
                }
            }
        }
        *px = [
            c[0].round() as u8,
            c[1].round() as u8,
            c[2].round() as u8,
            255,
        ];
    }
}

/// Paints the shadow of a picture at `at` with corner radius `radius`:
/// offset down, blurred and dark, as CSS draws a box shadow, so it shows
/// only outside the picture (a see-through picture does not show it).
fn paint_shadow(frame: &mut Pixmap, at: SkRect, radius: f32, shadow: Shadow, unit: f32) {
    let (dy, blur_radius, strength) = match shadow {
        Shadow::None => return,
        Shadow::Soft => (6.0, 20.0, 0.18),
        Shadow::Deep => (22.0, 56.0, 0.38),
    };
    let (dy, sigma) = (dy * unit, blur_radius * unit / 2.0);
    let reach = 3.0 * sigma + 1.0;
    let Some(cast) = SkRect::from_xywh(at.left(), at.top() + dy, at.width(), at.height()) else {
        return;
    };
    let x0 = (at.left() - reach).floor();
    let y0 = (at.top().min(cast.top()) - reach).floor();
    let x1 = (at.right() + reach).ceil();
    let y1 = (at.bottom().max(cast.bottom()) + reach).ceil();
    // The shadow is smooth, so it is worked out on a coarser grid and
    // scaled up: `cell` frame pixels per grid pixel.
    let cell = (sigma / 4.0).max(1.0);
    let gw = ((x1 - x0) / cell).ceil() as u32 + 1;
    let gh = ((y1 - y0) / cell).ceil() as u32 + 1;
    let Some(mut grid) = Pixmap::new(gw, gh) else {
        return;
    };
    let to_grid = Transform::from_translate(-x0, -y0).post_scale(1.0 / cell, 1.0 / cell);
    if let Some(path) = round_rect(cast, radius) {
        grid.fill_path(
            &path,
            &solid(Color::BLACK),
            FillRule::Winding,
            to_grid,
            None,
        );
    }
    let mut alpha: Vec<f32> = grid
        .pixels()
        .iter()
        .map(|p| p.alpha() as f32 / 255.0)
        .collect();
    blur(&mut alpha, gw as usize, gh as usize, sigma / cell);
    for (px, a) in grid
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(&alpha)
    {
        *px = [
            0,
            0,
            0,
            (a.clamp(0.0, 1.0) * strength * 255.0).round() as u8,
        ];
    }
    // The area round the picture, minus the picture itself.
    let mut pb = PathBuilder::new();
    if let Some(outer) = SkRect::from_ltrb(x0, y0, x1, y1) {
        pb.push_rect(outer);
    }
    if let Some(inner) = round_rect(at, radius) {
        pb.push_path(&inner);
    }
    let Some(area) = pb.finish() else {
        return;
    };
    let paint = Paint {
        shader: Pattern::new(
            grid.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            1.0,
            Transform::from_scale(cell, cell).post_translate(x0, y0),
        ),
        anti_alias: true,
        ..Paint::default()
    };
    frame.fill_path(
        &area,
        &paint,
        FillRule::EvenOdd,
        Transform::identity(),
        None,
    );
}

/// Draws the finished picture `pic` into the frame at `at`, its corners
/// rounded to `radius`. `pic`'s pixel (0, 0) lands on `at`'s top-left,
/// pixel for pixel (no resampling).
fn place_picture(frame: &mut Pixmap, pic: PixmapRef, at: SkRect, radius: f32) {
    let Some(path) = round_rect(at, radius) else {
        return;
    };
    let paint = Paint {
        shader: Pattern::new(
            pic,
            SpreadMode::Pad,
            FilterQuality::Nearest,
            1.0,
            Transform::from_translate(at.left(), at.top()),
        ),
        anti_alias: true,
        ..Paint::default()
    };
    frame.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
}

/// Blurs a single-channel `w` by `h` image in place, close to a Gaussian
/// of standard deviation `sigma` (three box passes each way). Outside the
/// image counts as zero.
fn blur(buf: &mut [f32], w: usize, h: usize, sigma: f32) {
    if sigma.is_nan() || sigma <= 0.0 || w == 0 || h == 0 {
        return;
    }
    let mut tmp = vec![0f32; buf.len()];
    for r in box_radii(sigma) {
        if r == 0 {
            continue;
        }
        for y in 0..h {
            box_line(&buf[y * w..(y + 1) * w], &mut tmp[y * w..(y + 1) * w], r);
        }
        let mut col = vec![0f32; h];
        let mut out = vec![0f32; h];
        for x in 0..w {
            for y in 0..h {
                col[y] = tmp[y * w + x];
            }
            box_line(&col, &mut out, r);
            for y in 0..h {
                buf[y * w + x] = out[y];
            }
        }
    }
}

/// One box blur of radius `r` along a line, zero outside it.
fn box_line(src: &[f32], dst: &mut [f32], r: usize) {
    let n = src.len();
    let norm = 1.0 / (2 * r + 1) as f32;
    let mut acc: f32 = src[..n.min(r + 1)].iter().sum();
    for i in 0..n {
        dst[i] = acc * norm;
        if i + r + 1 < n {
            acc += src[i + r + 1];
        }
        if i >= r {
            acc -= src[i - r];
        }
    }
}

/// Radii of three box blurs that together approximate a Gaussian of
/// standard deviation `sigma` (Kovesi's method).
fn box_radii(sigma: f32) -> [usize; 3] {
    let n = 3.0;
    let ideal = (12.0 * sigma * sigma / n + 1.0).sqrt();
    let mut lower = ideal.floor() as i64;
    if lower % 2 == 0 {
        lower -= 1;
    }
    let lower = lower.max(1);
    let upper = lower + 2;
    let l = lower as f32;
    let m = ((12.0 * sigma * sigma - n * l * l - 4.0 * n * l - 3.0 * n) / (-4.0 * l - 4.0)).round();
    [0, 1, 2].map(|i| {
        let size = if (i as f32) < m { lower } else { upper };
        ((size - 1) / 2) as usize
    })
}

#[cfg(test)]
mod tests {
    use super::super::background::Preset;
    use super::super::shape::{Brush, Style};
    use super::super::text::test_font;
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

    /// Repeatable noise: a small xorshift seeded by the position.
    fn noise_at(x: u32, y: u32, salt: u32) -> u8 {
        let mut v = x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ salt;
        v ^= v << 13;
        v ^= v >> 17;
        v ^= v << 5;
        (v >> 8) as u8
    }

    /// Opaque noise.
    fn noise(w: u32, h: u32) -> Picture {
        picture(w, h, |x, y| {
            [noise_at(x, y, 1), noise_at(x, y, 2), noise_at(x, y, 3), 255]
        })
    }

    /// A smooth opaque gradient.
    fn smooth(w: u32, h: u32) -> Picture {
        picture(w, h, |x, y| {
            [(x * 255 / w) as u8, (y * 255 / h) as u8, 128, 255]
        })
    }

    fn px(p: &Picture, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * p.width + x) * 4) as usize;
        p.rgba[i..i + 4].try_into().unwrap()
    }

    fn style(hex: &str) -> Style {
        Style {
            color: Rgba::from_hex(hex).unwrap(),
            opacity: 100,
            width_ix: 1,
        }
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    fn close(a: [u8; 4], b: [u8; 4], tol: i16) -> bool {
        a.iter()
            .zip(&b)
            .all(|(x, y)| (*x as i16 - *y as i16).abs() <= tol)
    }

    #[test]
    fn export_without_edits_is_identical() {
        let src = picture(64, 48, |x, y| {
            [
                noise_at(x, y, 1),
                noise_at(x, y, 2),
                noise_at(x, y, 3),
                noise_at(x, y, 4),
            ]
        });
        let doc = Document::new(64, 48);
        assert_eq!(Renderer::new(src.clone()).export(&doc, None).unwrap(), src);
    }

    #[test]
    fn mosaic_blocks_are_flat() {
        let src = noise(800, 600);
        let mut doc = Document::new(800, 600);
        doc.add(
            ShapeKind::Blur {
                rect: rect(50.0, 50.0, 100.0, 100.0),
            },
            style("#ff6a1a"),
        );
        let out = Renderer::new(src.clone()).export(&doc, None).unwrap();
        // Block = max(12, 800 / 40) = 20: a 5 by 5 grid from (50, 50).
        for by in 0..5 {
            for bx in 0..5 {
                let (x0, y0) = (50 + bx * 20, 50 + by * 20);
                let mut sum = [0u64; 4];
                for y in y0..y0 + 20 {
                    for x in x0..x0 + 20 {
                        let p = px(&src, x, y);
                        for c in 0..4 {
                            sum[c] += p[c] as u64;
                        }
                    }
                }
                let mean = sum.map(|v| (v as f64 / 400.0).round() as u8);
                for y in y0..y0 + 20 {
                    for x in x0..x0 + 20 {
                        assert_eq!(px(&out, x, y), mean, "block {bx},{by} at {x},{y}");
                    }
                }
            }
        }
        // Outside the blur nothing changed.
        assert_eq!(px(&out, 49, 49), px(&src, 49, 49));
        assert_eq!(px(&out, 150, 150), px(&src, 150, 150));
    }

    #[test]
    fn mosaic_reads_original_not_shapes() {
        let src = noise(800, 600);
        let mut doc = Document::new(800, 600);
        // A red box whose left side runs through the blur at x = 60.
        doc.add(
            ShapeKind::Box {
                rect: rect(60.0, 60.0, 200.0, 200.0),
            },
            style("#ff0000"),
        );
        doc.add(
            ShapeKind::Blur {
                rect: rect(50.0, 50.0, 100.0, 100.0),
            },
            style("#ff6a1a"),
        );
        let out = Renderer::new(src.clone()).export(&doc, None).unwrap();
        // The block 50..70 x 90..110 holds the box's side but its colour is
        // the mean of the original pixels.
        let mut sum = [0u64; 3];
        for y in 90..110 {
            for x in 50..70 {
                let p = px(&src, x, y);
                for c in 0..3 {
                    sum[c] += p[c] as u64;
                }
            }
        }
        let mean = sum.map(|v| (v as f64 / 400.0).round() as u8);
        assert_eq!(px(&out, 52, 100), [mean[0], mean[1], mean[2], 255]);
        // The box is drawn after the mosaic, on top of it.
        assert_eq!(px(&out, 60, 100), [255, 0, 0, 255]);
    }

    #[test]
    fn blur_ignores_its_opacity() {
        let src = noise(800, 600);
        let blurred = |opacity| {
            let mut doc = Document::new(800, 600);
            doc.add(
                ShapeKind::Blur {
                    rect: rect(50.0, 50.0, 100.0, 100.0),
                },
                Style {
                    opacity,
                    ..style("#ff6a1a")
                },
            );
            Renderer::new(src.clone()).export(&doc, None).unwrap()
        };
        // A faint blur would let the picture show through; it never does.
        assert_eq!(blurred(10), blurred(100));
    }

    /// A document with one of everything that draws without a font.
    fn busy_doc(w: u32, h: u32) -> Document {
        let mut doc = Document::new(w, h);
        let pts: Vec<(f32, f32)> = (0..30)
            .map(|i| {
                (
                    20.0 + i as f32 * 10.0,
                    100.0 + (i as f32 * 0.7).sin() * 40.0,
                )
            })
            .collect();
        for brush in Brush::ALL {
            doc.add(
                ShapeKind::Stroke {
                    brush,
                    points: pts.clone(),
                },
                style("#30a46c"),
            );
        }
        doc.add(
            ShapeKind::Arrow {
                from: (30.0, 250.0),
                to: (300.0, 200.0),
            },
            Style {
                opacity: 60,
                ..style("#e5484d")
            },
        );
        doc.add(
            ShapeKind::Box {
                rect: rect(40.0, 40.0, 150.0, 90.0),
            },
            style("#0a84ff"),
        );
        doc.add(
            ShapeKind::Circle {
                rect: rect(200.0, 50.0, 120.0, 80.0),
            },
            style("#f5c400"),
        );
        doc.add(
            ShapeKind::Blur {
                rect: rect(250.0, 150.0, 100.0, 80.0),
            },
            style("#000000"),
        );
        doc.set_crop(Some(rect(10.0, 20.0, 360.0, 250.0)));
        doc.set_background(Some(Background::default()));
        doc
    }

    #[test]
    fn export_does_not_depend_on_view_scale() {
        let src = noise(400, 300);
        let doc = busy_doc(400, 300);
        let mut used = Renderer::new(src.clone());
        used.view(&doc, None, 0.37);
        used.view(&doc, None, 0.81);
        let after_views = used.export(&doc, None).unwrap();
        assert_eq!(after_views, Renderer::new(src).export(&doc, None).unwrap());
    }

    #[test]
    fn view_matches_export_downscaled() {
        let src = smooth(400, 300);
        let mut doc = Document::new(400, 300);
        doc.add(
            ShapeKind::Box {
                rect: rect(50.0, 40.0, 200.0, 150.0),
            },
            style("#e5484d"),
        );
        let mut r = Renderer::new(src);
        let full = r.export(&doc, None).unwrap();
        let half = r.view(&doc, None, 0.5).unwrap();
        assert_eq!((half.width, half.height), (200, 150));
        let mut diff = 0u64;
        for y in 0..150 {
            for x in 0..200 {
                let quad = [0, 1, 2, 3].map(|i| px(&full, x * 2 + i % 2, y * 2 + i / 2));
                for (c, v) in px(&half, x, y).into_iter().enumerate() {
                    let mean = quad.iter().map(|q| q[c] as f64).sum::<f64>() / 4.0;
                    diff += (v as i64 - mean.round() as i64).unsigned_abs();
                }
            }
        }
        let mean = diff as f64 / (200.0 * 150.0 * 4.0);
        assert!(mean < 3.0, "mean channel difference {mean}");
    }

    #[test]
    fn view_at_full_scale_matches_export() {
        let src = noise(400, 300);
        let doc = busy_doc(400, 300);
        let mut r = Renderer::new(src);
        let export = r.export(&doc, None).unwrap();
        let view = r.view(&doc, None, 1.0).unwrap();
        assert_eq!((view.width, view.height), (export.width, export.height));
        let worst = view
            .rgba
            .iter()
            .zip(&export.rgba)
            .map(|(a, b)| (*a as i16 - *b as i16).abs())
            .max()
            .unwrap();
        assert!(worst <= 3, "largest channel difference {worst}");
    }

    #[test]
    fn crop_cuts_size() {
        let src = noise(1000, 600);
        let mut doc = Document::new(1000, 600);
        doc.set_crop(Some(rect(100.0, 100.0, 400.0, 300.0)));
        let out = Renderer::new(src.clone()).export(&doc, None).unwrap();
        assert_eq!((out.width, out.height), (400, 300));
        assert_eq!(px(&out, 0, 0), px(&src, 100, 100));
        assert_eq!(px(&out, 399, 299), px(&src, 499, 399));
    }

    #[test]
    fn crop_keeps_the_original_unit() {
        // Padding stays 56 units of the 1000 px original after a crop.
        let mut doc = Document::new(1000, 600);
        doc.set_crop(Some(rect(0.0, 0.0, 200.0, 100.0)));
        doc.set_background(Some(Background::default()));
        let r = Renderer::new(noise(1000, 600));
        let place = r.placement(&doc);
        assert_eq!((place.frame.width, place.frame.height), (312, 212));
        assert_eq!((place.crop.w, place.crop.h), (200, 100));
    }

    #[test]
    fn background_frame_size() {
        let mut doc = Document::new(1000, 600);
        doc.set_background(Some(Background::default()));
        let out = Renderer::new(noise(1000, 600)).export(&doc, None).unwrap();
        assert_eq!((out.width, out.height), (1112, 712));
    }

    #[test]
    fn background_corner_pixel_is_fill() {
        let mut doc = Document::new(1000, 600);
        let bg = Background::default();
        doc.set_background(Some(bg));
        let out = Renderer::new(noise(1000, 600)).export(&doc, None).unwrap();
        // The mesh at the centre of pixel (0, 0): each blob fades linearly
        // from its colour to clear, laid over the base in order.
        let Fill::Mesh { base, blobs } = bg.fill() else {
            panic!("the default background is a mesh");
        };
        let (w, h) = (1112.0f32, 712.0f32);
        let mut c = [base.r as f32, base.g as f32, base.b as f32];
        for (x, y, col, fade) in blobs {
            let d = (0.5 - x * w).hypot(0.5 - y * h);
            let a = 1.0 - (d / (fade * w.max(h))).clamp(0.0, 1.0);
            let col = [col.r as f32, col.g as f32, col.b as f32];
            for i in 0..3 {
                c[i] = col[i] * a + c[i] * (1.0 - a);
            }
        }
        let want = [
            c[0].round() as u8,
            c[1].round() as u8,
            c[2].round() as u8,
            255,
        ];
        assert!(
            close(px(&out, 0, 0), want, 2),
            "{:?} vs {want:?}",
            px(&out, 0, 0)
        );

        // A linear preset starts with its first stop.
        doc.set_background(Some(Background {
            preset: Preset::Sunset,
            ..bg
        }));
        let out = Renderer::new(noise(1000, 600)).export(&doc, None).unwrap();
        assert!(close(px(&out, 0, 0), [0xff, 0x9a, 0x5a, 255], 1));
        assert!(close(px(&out, 1111, 711), [0xff, 0x5e, 0x62, 255], 1));
    }

    #[test]
    fn swatch_is_the_fill_alone() {
        let sunset = fill_swatch(&Preset::Sunset.fill(0), 52, 48, 0.0).unwrap();
        assert_eq!((sunset.width, sunset.height), (52, 48));
        assert_eq!(sunset.rgba.len(), 52 * 48 * 4);
        assert!(close(
            [
                sunset.rgba[0],
                sunset.rgba[1],
                sunset.rgba[2],
                sunset.rgba[3]
            ],
            [0xff, 0x9a, 0x5a, 255],
            4
        ));
        // The same seed always gives the same tile; another seed another.
        let a = fill_swatch(&Preset::Random.fill(7), 52, 48, 0.0).unwrap();
        let b = fill_swatch(&Preset::Random.fill(7), 52, 48, 0.0).unwrap();
        let c = fill_swatch(&Preset::Random.fill(8), 52, 48, 0.0).unwrap();
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(fill_swatch(&Preset::Sky.fill(0), 0, 10, 0.0).is_none());
    }

    #[test]
    fn swatch_corners_are_rounded() {
        let tile = fill_swatch(&Preset::Sunset.fill(0), 52, 48, 8.0).unwrap();
        let alpha = |x: usize, y: usize| tile.rgba[(y * 52 + x) * 4 + 3];
        // The corners are cut away; the edges' middles and the centre stay.
        for (x, y) in [(0, 0), (51, 0), (0, 47), (51, 47)] {
            assert_eq!(alpha(x, y), 0, "corner {x},{y}");
        }
        for (x, y) in [(26, 0), (0, 24), (51, 24), (26, 47), (26, 24)] {
            assert_eq!(alpha(x, y), 255, "edge {x},{y}");
        }
    }

    #[test]
    fn linear_matches_css_135deg_on_wide_frame() {
        let mut doc = Document::new(1000, 600);
        doc.set_background(Some(Background {
            preset: Preset::Sunset,
            ..Background::default()
        }));
        let out = Renderer::new(noise(1000, 600)).export(&doc, None).unwrap();
        let (w, h) = (1112.0f32, 712.0f32);
        // CSS: the gradient line runs through the centre at 135 degrees and
        // is (W + H) / sqrt 2 long, so a corner pixel's position along it is
        // its offset from the centre projected on (1, 1) / sqrt 2.
        let at = |x: f32, y: f32| ((x - w / 2.0) + (y - h / 2.0)) / (w + h) + 0.5;
        let lerp = |t: f32| {
            let (a, b) = ([0xffu8, 0x9a, 0x5a], [0xffu8, 0x5e, 0x62]);
            let c =
                [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t).round() as u8);
            [c[0], c[1], c[2], 255]
        };
        let t = at(1111.5, 0.5);
        assert!((t - 0.61).abs() < 0.01, "t = {t}");
        assert!(
            close(px(&out, 1111, 0), lerp(t), 2),
            "{:?} vs {:?}",
            px(&out, 1111, 0),
            lerp(t)
        );
        let t = at(0.5, 711.5);
        assert!(
            close(px(&out, 0, 711), lerp(t), 2),
            "{:?} vs {:?}",
            px(&out, 0, 711),
            lerp(t)
        );
    }

    #[test]
    fn background_keeps_picture_pixels() {
        let src = noise(300, 200);
        let mut doc = Document::new(300, 200);
        doc.set_background(Some(Background::default()));
        let out = Renderer::new(src.clone()).export(&doc, None).unwrap();
        // Padding 56 units of a 300 px picture is 17 px.
        let pad = 17;
        for (x, y) in [
            (150, 100),
            (0, 100),
            (299, 100),
            (150, 0),
            (150, 199),
            (10, 10),
        ] {
            assert_eq!(px(&out, x + pad, y + pad), px(&src, x, y), "at {x},{y}");
        }
        // The rounded corner shows the background, not the picture.
        assert_ne!(px(&out, pad, pad), px(&src, 0, 0));
    }

    #[test]
    fn shapes_stay_inside_the_picture() {
        let src = noise(300, 200);
        let mut doc = Document::new(300, 200);
        doc.set_background(Some(Background::default()));
        let plain = Renderer::new(src.clone()).export(&doc, None).unwrap();
        doc.add(
            ShapeKind::Line {
                from: (-100.0, 50.5),
                to: (400.0, 50.5),
            },
            Style {
                width_ix: 2,
                ..style("#000000")
            },
        );
        let lined = Renderer::new(src).export(&doc, None).unwrap();
        let pad = 17;
        // On the padding the frame is as it was; on the picture it is black.
        assert_eq!(px(&lined, pad - 5, pad + 50), px(&plain, pad - 5, pad + 50));
        assert_eq!(
            px(&lined, pad + 305, pad + 50),
            px(&plain, pad + 305, pad + 50)
        );
        assert_eq!(px(&lined, pad + 150, pad + 50), [0, 0, 0, 255]);
    }

    #[test]
    fn highlighter_self_overlap_is_even() {
        let src = picture(1000, 1000, |_, _| [255, 255, 255, 255]);
        let mut doc = Document::new(1000, 1000);
        // Right along y = 500, up, left, then down through (400, 500).
        doc.add(
            ShapeKind::Stroke {
                brush: Brush::Highlighter,
                points: vec![
                    (100.0, 500.0),
                    (700.0, 500.0),
                    (700.0, 300.0),
                    (400.0, 300.0),
                    (400.0, 800.0),
                ],
            },
            style("#0a84ff"),
        );
        let out = Renderer::new(src).export(&doc, None).unwrap();
        let once = px(&out, 250, 500);
        assert_ne!(once, [255, 255, 255, 255]);
        assert!(
            close(px(&out, 400, 500), once, 1),
            "{:?} vs {once:?}",
            px(&out, 400, 500)
        );
        // 35% of #0a84ff over white.
        assert!(close(once, [169, 212, 255, 255], 2), "{once:?}");
    }

    #[test]
    fn opacity_does_not_double_where_a_shape_overlaps_itself() {
        let src = picture(1000, 1000, |_, _| [255, 255, 255, 255]);
        let mut doc = Document::new(1000, 1000);
        doc.add(
            ShapeKind::Arrow {
                from: (100.0, 500.0),
                to: (800.0, 500.0),
            },
            Style {
                opacity: 50,
                ..style("#000000")
            },
        );
        let out = Renderer::new(src).export(&doc, None).unwrap();
        let shaft = px(&out, 400, 500);
        assert!(close(shaft, [128, 128, 128, 255], 1), "{shaft:?}");
        // Near the tip the head's strokes lie on the shaft.
        assert!(
            close(px(&out, 797, 500), shaft, 1),
            "{:?}",
            px(&out, 797, 500)
        );
    }

    #[test]
    fn neon_glows_outside_stroke() {
        let clear = picture(1000, 600, |_, _| [0, 0, 0, 0]);
        let line = |brush| {
            let mut doc = Document::new(1000, 600);
            doc.add(
                ShapeKind::Stroke {
                    brush,
                    points: vec![(100.0, 300.0), (500.0, 300.0), (900.0, 300.0)],
                },
                style("#ff00ff"),
            );
            Renderer::new(clear.clone()).export(&doc, None).unwrap()
        };
        // Medium is 4 px here, so 4 px off the centre line is 2 px past
        // the edge of the line.
        let neon = px(&line(Brush::Neon), 500, 304);
        assert!(neon[3] > 0, "{neon:?}");
        assert_eq!((neon[0], neon[1], neon[2]), (255, 0, 255));
        assert_eq!(px(&line(Brush::Pen), 500, 304)[3], 0);
    }

    #[test]
    fn steps_and_text_need_a_font() {
        let src = picture(1000, 1000, |_, _| [255, 255, 255, 255]);
        let mut doc = Document::new(1000, 1000);
        doc.add(ShapeKind::Step { at: (100.0, 100.0) }, style("#e5484d"));
        doc.add(
            ShapeKind::Text {
                at: (300.0, 300.0),
                text: "Hi".into(),
            },
            style("#e5484d"),
        );
        assert_eq!(Renderer::new(src.clone()).export(&doc, None).unwrap(), src);
        // With a font the badge is drawn: its colour inside (beside the
        // number), white ring.
        let out = Renderer::new(src).export(&doc, Some(&test_font())).unwrap();
        assert_eq!(px(&out, 108, 100), [0xe5, 0x48, 0x4d, 255]);
        assert_eq!(px(&out, 302, 310), [0xe5, 0x48, 0x4d, 255]);
    }

    /// Picture pixels in `[x0, x1) × [y0, y1)` equal to `c`.
    fn count(p: &Picture, (x0, y0, x1, y1): (u32, u32, u32, u32), c: [u8; 4]) -> usize {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .filter(|&(x, y)| px(p, x, y) == c)
            .count()
    }

    #[test]
    fn text_shape_renders_ink() {
        let font = test_font();
        // 2000 px wide: 2 px a unit, so the text is 36 px high.
        let src = picture(2000, 1000, |_, _| [0, 0, 0, 255]);
        let mut doc = Document::new(2000, 1000);
        let text = "Click اضغط Upgrade";
        doc.add(
            ShapeKind::Text {
                at: (100.0, 100.0),
                text: text.into(),
            },
            style("#0a84ff"),
        );
        let out = Renderer::new(src).export(&doc, Some(&font)).unwrap();
        let (w, h) = super::super::text::text_box(&font, text, 2.0);
        let label = (100, 100, 100 + w as u32, 100 + h as u32);
        let ink = super::super::color::text_on(Rgba::from_hex("#0a84ff").unwrap());
        assert!(count(&out, label, [ink.r, ink.g, ink.b, 255]) > 200);
        assert!(count(&out, label, [0x0a, 0x84, 0xff, 255]) > 1000);
        // Nothing past the label's right and bottom edges.
        let right = 100 + w.ceil() as u32 + 1;
        assert_eq!(px(&out, right, 120), [0, 0, 0, 255]);
        assert_eq!(px(&out, 120, 100 + h.ceil() as u32 + 1), [0, 0, 0, 255]);
    }

    #[test]
    fn empty_text_draws_nothing() {
        let src = noise(300, 200);
        let mut doc = Document::new(300, 200);
        doc.add(
            ShapeKind::Text {
                at: (10.0, 10.0),
                text: String::new(),
            },
            style("#0a84ff"),
        );
        let out = Renderer::new(src.clone())
            .export(&doc, Some(&test_font()))
            .unwrap();
        assert_eq!(out, src);
    }

    #[test]
    fn step_badges_show_their_numbers() {
        let font = test_font();
        // 3 px a unit: the badge is 84 px across, the number 39 px high.
        let src = picture(3000, 600, |_, _| [255, 255, 255, 255]);
        let mut doc = Document::new(3000, 600);
        for x in [300.0, 600.0, 900.0] {
            doc.add(ShapeKind::Step { at: (x, 300.0) }, style("#f5c400"));
        }
        let out = Renderer::new(src).export(&doc, Some(&font)).unwrap();
        let ink = [0x1d, 0x1d, 0x1f, 255];
        let badge = |cx: u32| {
            let disc = (cx - 36, 264, cx + 36, 336);
            assert!(count(&out, disc, ink) > 20, "no number at {cx}");
            // The number's ink is centred on the badge.
            let inked: Vec<(u32, u32)> = (264..336)
                .flat_map(|y| (cx - 36..cx + 36).map(move |x| (x, y)))
                .filter(|&(x, y)| px(&out, x, y) == ink)
                .collect();
            let mid = |f: fn(&(u32, u32)) -> u32| {
                let lo = inked.iter().map(f).min().unwrap() as f32;
                let hi = inked.iter().map(f).max().unwrap() as f32;
                (lo + hi + 1.0) / 2.0
            };
            let (mx, my) = (mid(|p| p.0), mid(|p| p.1));
            assert!(
                (mx - cx as f32).abs() <= 2.0 && (my - 300.0).abs() <= 2.0,
                "{mx} {my}"
            );
            (264..336)
                .flat_map(|y| (cx - 36..cx + 36).map(move |x| (x, y)))
                .map(|(x, y)| px(&out, x, y))
                .collect::<Vec<_>>()
        };
        let (one, two, three) = (badge(300), badge(600), badge(900));
        assert_ne!(one, two);
        assert_ne!(two, three);
        assert_ne!(one, three);
    }

    #[test]
    fn degenerate_shapes_do_not_panic() {
        let src = noise(120, 80);
        let mut doc = Document::new(120, 80);
        let s = style("#ff6a1a");
        for brush in Brush::ALL {
            for points in [vec![], vec![(5.0, 5.0)], vec![(5.0, 5.0), (5.0, 5.0)]] {
                doc.add(ShapeKind::Stroke { brush, points }, s);
            }
        }
        doc.add(
            ShapeKind::Arrow {
                from: (9.0, 9.0),
                to: (9.0, 9.0),
            },
            s,
        );
        doc.add(
            ShapeKind::Line {
                from: (1.0, 1.0),
                to: (1.0, 1.0),
            },
            s,
        );
        for r in [
            rect(10.0, 10.0, 0.0, 0.0),
            rect(10.0, 10.0, 0.0, 30.0),
            rect(500.0, 500.0, 10.0, 10.0),
            rect(-50.0, -50.0, 60.0, 60.0),
            rect(f32::NAN, 0.0, 10.0, 10.0),
        ] {
            doc.add(ShapeKind::Box { rect: r }, s);
            doc.add(ShapeKind::Circle { rect: r }, s);
            doc.add(ShapeKind::Blur { rect: r }, s);
        }
        doc.add(
            ShapeKind::Step {
                at: (f32::NAN, 3.0),
            },
            s,
        );
        for (at, text) in [
            ((f32::NAN, 3.0), "x"),
            ((f32::INFINITY, 3.0), "x"),
            ((-500.0, -500.0), "off the picture"),
            ((5.0, 5.0), "\n\n"),
            ((5.0, 5.0), "\u{200f}\u{202e}\u{0301}"),
        ] {
            doc.add(
                ShapeKind::Text {
                    at,
                    text: text.into(),
                },
                s,
            );
        }
        doc.set_background(Some(Background::default()));
        let font = test_font();
        let mut r = Renderer::new(src);
        r.export(&doc, Some(&font)).unwrap();
        for scale in [1.0, 0.5, 0.001, 0.0, -1.0, f32::NAN, 3.0] {
            assert!(r.view(&doc, Some(&font), scale).is_some(), "{scale}");
        }
    }

    #[test]
    fn export_failure_is_an_error() {
        let mut doc = Document::new(100_000, 1000);
        doc.add(
            ShapeKind::Blur {
                rect: rect(10.0, 10.0, 100.0, 100.0),
            },
            style("#000000"),
        );
        doc.set_background(Some(Background::default()));
        // A frame over 80 million pixels even without padding. The bytes
        // are never touched, so none are needed.
        let huge = Renderer::new(Picture {
            width: 100_000,
            height: 1000,
            rgba: Vec::new(),
        });
        assert_eq!(
            huge.export(&doc, None),
            Err(ExportError::TooLarge {
                pixels: 100_000_000
            })
        );
        // Bytes that do not match the size, or no pixels at all: never the
        // original handed back as if it were the edited picture.
        for broken in [
            Picture {
                width: 10,
                height: 10,
                rgba: vec![0; 12],
            },
            Picture {
                width: 0,
                height: 0,
                rgba: Vec::new(),
            },
        ] {
            let mut r = Renderer::new(broken);
            assert_eq!(r.export(&doc, None), Err(ExportError::Render));
            assert_eq!(r.view(&doc, None, 0.5), None);
        }
    }

    #[test]
    fn view_size_is_the_scaled_frame() {
        let mut doc = Document::new(1000, 600);
        doc.set_background(Some(Background::default()));
        let mut r = Renderer::new(smooth(1000, 600));
        let v = r.view(&doc, None, 0.5).unwrap();
        assert_eq!((v.width, v.height), (556, 356));
        // Out-of-range scales count as 1.
        let v = r.view(&doc, None, 0.0).unwrap();
        assert_eq!((v.width, v.height), (1112, 712));
        let v = r.view(&doc, None, 2.0).unwrap();
        assert_eq!((v.width, v.height), (1112, 712));
    }

    #[test]
    fn view_mosaic_matches_the_export_blocks() {
        let src = noise(800, 600);
        let mut doc = Document::new(800, 600);
        doc.add(
            ShapeKind::Blur {
                rect: rect(100.0, 100.0, 200.0, 200.0),
            },
            style("#000000"),
        );
        let mut r = Renderer::new(src);
        let export = r.export(&doc, None).unwrap();
        let view = r.view(&doc, None, 0.5).unwrap();
        // The centre of each 20 px block lands on a 10 px block in the view.
        for (bx, by) in [(0, 0), (3, 4), (9, 9)] {
            let (x, y) = (100 + bx * 20 + 10, 100 + by * 20 + 10);
            assert!(
                close(px(&view, x / 2, y / 2), px(&export, x, y), 1),
                "block {bx},{by}"
            );
        }
    }

    #[test]
    fn view_mosaic_matches_export_on_partial_alpha() {
        // Half see-through noise: where the view drew the mosaic over the
        // picture, the original would show through the blocks.
        let src = picture(400, 300, |x, y| {
            [
                noise_at(x, y, 1),
                noise_at(x, y, 2),
                noise_at(x, y, 3),
                96 + noise_at(x, y, 4) / 2,
            ]
        });
        let mut doc = Document::new(400, 300);
        doc.add(
            ShapeKind::Blur {
                rect: rect(40.0, 40.0, 200.0, 160.0),
            },
            style("#000000"),
        );
        let mut r = Renderer::new(src);
        let export = r.export(&doc, None).unwrap();
        let view = r.view(&doc, None, 1.0).unwrap();
        for y in 40..200 {
            for x in 40..240 {
                assert!(
                    close(px(&view, x, y), px(&export, x, y), 3),
                    "pixel {x},{y}: view {:?}, export {:?}",
                    px(&view, x, y),
                    px(&export, x, y)
                );
            }
        }
    }

    #[test]
    fn to_view_from_view_inverse() {
        for (scale, frame, crop, p) in [
            (0.35, (56, 56), (0, 0), (10.0, 20.0)),
            (1.0, (0, 0), (100, 50), (123.5, 77.25)),
            (0.81, (17, 120), (33, 9), (-4.0, 900.0)),
        ] {
            let v = to_view(scale, frame, crop, p);
            let back = from_view(scale, frame, crop, v);
            assert!(
                (back.0 - p.0).abs() < 0.01 && (back.1 - p.1).abs() < 0.01,
                "{p:?} -> {v:?} -> {back:?}"
            );
        }
        // The picture's top-left after the crop sits at the frame origin.
        assert_eq!(
            to_view(0.5, (56, 56), (100, 50), (100.0, 50.0)),
            (28.0, 28.0)
        );
    }

    #[test]
    #[ignore = "timing; run with --release -- --ignored"]
    fn view_is_fast_enough() {
        let src = noise(2880, 1800);
        let mut doc = Document::new(2880, 1800);
        for i in 0..20 {
            let o = i as f32 * 100.0;
            let kind = match i % 5 {
                0 => ShapeKind::Stroke {
                    brush: Brush::ALL[i % 5],
                    points: (0..60)
                        .map(|k| {
                            (
                                200.0 + o + k as f32 * 20.0,
                                300.0 + (k as f32 * 0.3).sin() * 200.0,
                            )
                        })
                        .collect(),
                },
                1 => ShapeKind::Arrow {
                    from: (100.0 + o, 1500.0),
                    to: (600.0 + o, 900.0),
                },
                2 => ShapeKind::Box {
                    rect: rect(100.0 + o, 800.0, 400.0, 300.0),
                },
                3 => ShapeKind::Stroke {
                    brush: [Brush::Highlighter, Brush::Neon][i % 2],
                    points: (0..60)
                        .map(|k| {
                            (
                                100.0 + k as f32 * 40.0,
                                1000.0 + o / 4.0 + (k as f32 * 0.2).cos() * 80.0,
                            )
                        })
                        .collect(),
                },
                _ => ShapeKind::Blur {
                    rect: rect(o, 1200.0, 300.0, 200.0),
                },
            };
            doc.add(kind, style("#ff6a1a"));
        }
        doc.set_background(Some(Background::default()));
        let mut r = Renderer::new(src);
        assert!(r.view(&doc, None, 0.35).is_some());
        let runs = 20;
        let start = std::time::Instant::now();
        for _ in 0..runs {
            r.view(&doc, None, 0.35);
        }
        let each = start.elapsed() / runs;
        eprintln!("view at 0.35 of 2880x1800 with 20 shapes: {each:?}");
        // While the background panel changes padding every frame.
        let start = std::time::Instant::now();
        for i in 0..runs {
            doc.set_background(Some(Background {
                padding: 40 + (i % 2) as u8,
                ..Background::default()
            }));
            r.view(&doc, None, 0.35);
        }
        eprintln!(
            "same, background changed each time: {:?}",
            start.elapsed() / runs
        );
        assert!(each.as_millis() < 16, "{each:?}");
    }
}
