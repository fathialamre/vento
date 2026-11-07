//! The Markup window's arithmetic, apart from the window so it can be
//! tested: how large the window opens, how the picture fits its area, how
//! a pointer position maps to a picture point and back, what a drag draws,
//! where a selected shape's handles are, and the texts the window shows.

use std::path::PathBuf;

use vento_core::convert::looks_like_image;
use vento_core::i18n::{fill, tr, trn};
use vento_core::markup::brush;
use vento_core::markup::doc::Document;
use vento_core::markup::render::{ARROW_HEAD, Placement, from_view, to_view};
use vento_core::markup::shape::{Brush, Handle, Rect, STEP_RADIUS, Shape, ShapeKind, Style};
use vento_core::markup::tool::Tool;
use vento_platform::DecodeError;

/// The toolbar's and the footer's heights, in logical points (matches
/// `markup.slint`).
pub const TOOLBAR_H: f64 = 56.0;
pub const FOOTER_H: f64 = 46.0;
/// Room kept between the picture and the edges of its area, in points.
pub const AREA_PAD: f32 = 24.0;
/// The smallest window, in points, on a screen large enough for it.
pub const MIN_W: f64 = 1040.0;
pub const MIN_H: f64 = 700.0;
/// The share of the screen the window may take when it opens.
pub const SCREEN_SHARE: f64 = 0.85;
/// The share of the screen's work area the smallest window may take, so
/// on a small screen (1280 × 720, a 1024 × 768 VM) the footer and Save
/// stay on it.
pub const MIN_SHARE: f64 = 0.95;
/// How near a shape a click selects it, in points.
pub const HIT_SLACK: f32 = 6.0;
/// How far the pointer moves, in points, before a drag starts a shape.
pub const DRAW_START: f32 = 3.0;
/// The smallest drawn shape that is added, in picture pixels: a box's
/// sides, a line's length.
pub const MIN_SHAPE: f32 = 2.0;

/// The scale that fits a `frame` (picture pixels) into an `area` (points),
/// keeping its ratio: the smaller of the two side ratios. A side of zero
/// counts as 1.
pub fn fit_scale(frame: (u32, u32), area: (f32, f32)) -> f32 {
    let (fw, fh) = (frame.0.max(1) as f32, frame.1.max(1) as f32);
    let (aw, ah) = (area.0.max(1.0), area.1.max(1.0));
    (aw / fw).min(ah / fh)
}

/// Points per picture pixel in the window: the frame fitted into the area
/// inside its padding, never enlarged past one point per pixel.
pub fn display_scale(frame: (u32, u32), area: (f32, f32)) -> f32 {
    let inner = (area.0 - 2.0 * AREA_PAD, area.1 - 2.0 * AREA_PAD);
    fit_scale(frame, inner).min(1.0)
}

/// The scale the renderer draws at for a display scale on a screen with
/// `dpr` pixels per point: one drawn pixel per screen pixel, never more than
/// the picture has.
pub fn render_scale(display: f32, dpr: f32) -> f32 {
    let dpr = if dpr.is_finite() && dpr > 0.0 {
        dpr
    } else {
        1.0
    };
    (display * dpr).min(1.0)
}

/// The smallest window, in points, on a screen whose work area is `screen`
/// points: [`MIN_W`] × [`MIN_H`], or [`MIN_SHARE`] of the work area where
/// that is less.
pub fn min_size(screen: (f64, f64)) -> (f64, f64) {
    let share = |side: f64, min: f64| (side.max(1.0) * MIN_SHARE).floor().clamp(1.0, min);
    (share(screen.0, MIN_W), share(screen.1, MIN_H))
}

/// The window's size, in points, for a picture of `picture` pixels on a
/// screen whose work area is `screen` points: the picture at one point per
/// pixel with the toolbar, footer and padding round it, shrunk to fit
/// within [`SCREEN_SHARE`] of the work area, and never smaller than
/// [`min_size`] (which always fits the work area).
pub fn window_size(picture: (u32, u32), screen: (f64, f64)) -> (f64, f64) {
    let pad = 2.0 * f64::from(AREA_PAD);
    let chrome = TOOLBAR_H + FOOTER_H + pad;
    let (max_w, max_h) = (screen.0 * SCREEN_SHARE, screen.1 * SCREEN_SHARE);
    let (pw, ph) = (f64::from(picture.0.max(1)), f64::from(picture.1.max(1)));
    let fit = ((max_w - pad) / pw)
        .min((max_h - chrome) / ph)
        .clamp(0.0, 1.0);
    let (min_w, min_h) = min_size(screen);
    let w = (pw * fit + pad).max(min_w);
    let h = (ph * fit + chrome).max(min_h);
    (w.round(), h.round())
}

/// The picture point under `p`, a position in points from the shown
/// frame's top-left, at `display` points per pixel.
pub fn to_picture(place: &Placement, display: f32, p: (f32, f32)) -> (f32, f32) {
    from_view(display, frame_origin(place), crop_origin(place), p)
}

/// Where picture point `p` is shown, in points from the shown frame's
/// top-left; the inverse of [`to_picture`].
pub fn to_points(place: &Placement, display: f32, p: (f32, f32)) -> (f32, f32) {
    to_view(display, frame_origin(place), crop_origin(place), p)
}

/// Whether picture point `p` is on the part of the picture shown (inside
/// the crop, edges included).
pub fn in_crop(place: &Placement, p: (f32, f32)) -> bool {
    let c = place.crop;
    p.0 >= c.x as f32 && p.1 >= c.y as f32 && p.0 <= (c.x + c.w) as f32 && p.1 <= (c.y + c.h) as f32
}

/// Where the picture sits in its frame.
fn frame_origin(place: &Placement) -> (u32, u32) {
    (place.frame.pic_x, place.frame.pic_y)
}

/// The top-left of the part of the picture shown.
fn crop_origin(place: &Placement) -> (u32, u32) {
    (place.crop.x, place.crop.y)
}

/// The toast for a drop of `count` pictures on the Markup cell: only the
/// first opens, so more than one is said; one (or none) is not.
pub fn one_picture_toast_text(count: usize) -> Option<String> {
    (count > 1).then(|| tr("Markup opens one picture at a time"))
}

/// Applies `edit` to `doc` as an undo step of its own: a gesture still
/// open (a drag whose release was lost, or a key pressed during a drag) is
/// closed first, so the two never fold into one step.
pub fn own_step<R>(doc: &mut Document, edit: impl FnOnce(&mut Document) -> R) -> R {
    doc.end_gesture();
    edit(doc)
}

/// Gives shape `id` the style `f` makes of its own, as an undo step of its
/// own. A style the shape has already is no edit. Returns whether it was
/// changed.
pub fn restyle_if_changed(doc: &mut Document, id: u64, f: impl Fn(Style) -> Style) -> bool {
    let Some(old) = doc.shapes().iter().find(|s| s.id == id).map(|s| s.style) else {
        return false;
    };
    let new = f(old).clamped();
    if new == old {
        return false;
    }
    own_step(doc, |doc| doc.restyle(id, new));
    true
}

/// The toast for a picture that did not open, in Markup's own words; `None`
/// for a filesystem error, which is said with the system's message.
pub fn decode_error_text(error: &DecodeError) -> Option<String> {
    match error {
        DecodeError::TooLarge { .. } => Some(tr("This picture is too large to mark up")),
        DecodeError::NotAnImage | DecodeError::Unsupported => {
            Some(tr("Markup can't open this picture"))
        }
        DecodeError::Io(_) => None,
    }
}

/// The path Markup opens from a drop: the first that looks like a picture
/// by its name, else the first of all (its contents decide).
pub fn pick_picture(paths: &[PathBuf]) -> Option<&PathBuf> {
    paths
        .iter()
        .find(|p| looks_like_image(p))
        .or_else(|| paths.first())
}

/// How many of the dropped paths look like pictures (at least one when
/// there is any path, since the first is opened whatever it is).
pub fn picture_count(paths: &[PathBuf]) -> usize {
    let pictures = paths.iter().filter(|p| looks_like_image(p)).count();
    pictures.max(usize::from(!paths.is_empty()))
}

/// `to` moved so the line from `from` runs at a multiple of 45°, keeping
/// its length.
pub fn snap_45(from: (f32, f32), to: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let len = dx.hypot(dy);
    if len == 0.0 {
        return to;
    }
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (dy.atan2(dx) / step).round() * step;
    (from.0 + len * angle.cos(), from.1 + len * angle.sin())
}

/// `to` moved so the rectangle from `from` is a square, as large as the
/// drag's longer side, on the side the drag went.
pub fn square(from: (f32, f32), to: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let side = dx.abs().max(dy.abs());
    (from.0 + side.copysign(dx), from.1 + side.copysign(dy))
}

/// The shape a drag of `tool` from `start` to `end` draws (`points` are the
/// brush's samples so far), with Shift snapping lines to 45° and making
/// boxes square. `None` for tools that do not draw by dragging.
pub fn drawn_kind(
    tool: Tool,
    brush: Brush,
    start: (f32, f32),
    end: (f32, f32),
    points: &[(f32, f32)],
    shift: bool,
) -> Option<ShapeKind> {
    let line_end = if shift { snap_45(start, end) } else { end };
    let corner = if shift { square(start, end) } else { end };
    let rect = Rect {
        x: start.0,
        y: start.1,
        w: corner.0 - start.0,
        h: corner.1 - start.1,
    }
    .normalized();
    Some(match tool {
        Tool::Brush => ShapeKind::Stroke {
            brush,
            points: points.to_vec(),
        },
        Tool::Arrow => ShapeKind::Arrow {
            from: start,
            to: line_end,
        },
        Tool::Line => ShapeKind::Line {
            from: start,
            to: line_end,
        },
        Tool::Box => ShapeKind::Box { rect },
        Tool::Circle => ShapeKind::Circle { rect },
        Tool::Blur => ShapeKind::Blur { rect },
        Tool::Select | Tool::Crop | Tool::Step | Tool::Text => return None,
    })
}

/// Whether a drawn shape can be seen, so a slip of the pointer adds no
/// invisible edit: a Box, Circle or Blur needs [`MIN_SHAPE`] picture pixels
/// in both directions, a Line or Arrow that length. Other shapes always
/// show (a brush dot has its round end).
pub fn shows(kind: &ShapeKind) -> bool {
    match kind {
        ShapeKind::Box { rect } | ShapeKind::Circle { rect } | ShapeKind::Blur { rect } => {
            rect.w.abs() >= MIN_SHAPE && rect.h.abs() >= MIN_SHAPE
        }
        ShapeKind::Line { from, to } | ShapeKind::Arrow { from, to } => {
            (to.0 - from.0).hypot(to.1 - from.1) >= MIN_SHAPE
        }
        _ => true,
    }
}

/// How the shape being drawn is previewed: its line width in picture
/// pixels, its opacity (0–1) and whether its ends are round. Strokes take
/// their brush's look; Blur previews as a filled area instead.
pub fn draft_look(kind: &ShapeKind, w: f32, unit: f32) -> (f32, f32, bool) {
    match kind {
        ShapeKind::Stroke { brush, .. } => {
            let look = brush::look(*brush, w, unit);
            // Flat ends for the Highlighter and the Pencil, as their looks.
            let round = !matches!(brush, Brush::Highlighter | Brush::Pencil);
            (look.width, look.alpha, round)
        }
        _ => (w, 1.0, true),
    }
}

/// The shape being drawn as Slint path commands in the window's points
/// (`map` takes a picture point there), drawn over the picture until the
/// pointer goes up; the renderer draws it once it is added. `w` is the
/// line width and `unit` the reference unit, in picture pixels (for the
/// arrow's head, as the renderer makes it). Empty for shapes not drawn by
/// dragging.
pub fn draft_path(
    kind: &ShapeKind,
    w: f32,
    unit: f32,
    map: &dyn Fn((f32, f32)) -> (f32, f32),
) -> String {
    let at = |p: (f32, f32)| {
        let (x, y) = map(p);
        format!("{x:.1} {y:.1}")
    };
    let polyline = |points: &[(f32, f32)]| {
        points
            .iter()
            .enumerate()
            .map(|(i, &p)| format!("{} {}", if i == 0 { "M" } else { "L" }, at(p)))
            .collect::<Vec<_>>()
            .join(" ")
    };
    match kind {
        ShapeKind::Stroke { points, .. } => polyline(points),
        ShapeKind::Line { from, to } => polyline(&[*from, *to]),
        ShapeKind::Arrow { from, to } => {
            let shaft = polyline(&[*from, *to]);
            let (dx, dy) = (from.0 - to.0, from.1 - to.1);
            let len = dx.hypot(dy);
            if len == 0.0 {
                return shaft;
            }
            // As the renderer draws it: two strokes back from the tip, 30°
            // either side of the shaft.
            let head = (ARROW_HEAD * unit).max(5.0 * w);
            let (ux, uy) = (dx / len, dy / len);
            let (sin, cos) = 30f32.to_radians().sin_cos();
            let wing = |sign: f32| {
                (
                    to.0 + head * (ux * cos - sign * uy * sin),
                    to.1 + head * (sign * ux * sin + uy * cos),
                )
            };
            format!("{shaft} {}", polyline(&[wing(1.0), *to, wing(-1.0)]))
        }
        ShapeKind::Box { rect } | ShapeKind::Blur { rect } => {
            let r = rect.normalized();
            format!("{} Z", polyline(&[0, 1, 2, 3].map(|i| r.corner(i))))
        }
        ShapeKind::Circle { rect } => {
            let r = rect.normalized();
            let (a, b) = (map((r.x, r.y)), map((r.x + r.w, r.y + r.h)));
            let (rx, ry) = ((b.0 - a.0) / 2.0, (b.1 - a.1) / 2.0);
            let cy = (a.1 + b.1) / 2.0;
            format!(
                "M {:.1} {cy:.1} A {rx:.1} {ry:.1} 0 1 0 {:.1} {cy:.1} A {rx:.1} {ry:.1} 0 1 0 {:.1} {cy:.1} Z",
                a.0, b.0, a.0
            )
        }
        ShapeKind::Step { .. } | ShapeKind::Text { .. } => String::new(),
    }
}

/// A text label's size in picture pixels (from `markup::text::text_box`).
pub type TextSize<'a> = &'a dyn Fn(&str) -> (f32, f32);

/// The bounds of a shape in picture pixels, its line width included, when
/// one reference unit is `unit` pixels.
pub fn shape_bounds(shape: &Shape, unit: f32, text_size: TextSize<'_>) -> Rect {
    let w = shape.style.width_px(unit);
    match &shape.kind {
        ShapeKind::Stroke { brush, points } => {
            let half = brush::look(*brush, w, unit).width / 2.0;
            grown(points_bounds(points), half)
        }
        ShapeKind::Arrow { from, to } | ShapeKind::Line { from, to } => {
            grown(points_bounds(&[*from, *to]), w / 2.0)
        }
        ShapeKind::Box { rect } | ShapeKind::Circle { rect } => grown(rect.normalized(), w / 2.0),
        ShapeKind::Blur { rect } => rect.normalized(),
        ShapeKind::Step { at } => {
            let r = STEP_RADIUS * unit;
            Rect {
                x: at.0 - r,
                y: at.1 - r,
                w: 2.0 * r,
                h: 2.0 * r,
            }
        }
        ShapeKind::Text { at, text } => {
            let (tw, th) = text_size(text);
            Rect {
                x: at.0,
                y: at.1,
                w: tw,
                h: th,
            }
        }
    }
}

/// The smallest rectangle holding `points` (an empty one at the origin for
/// none).
fn points_bounds(points: &[(f32, f32)]) -> Rect {
    let Some(first) = points.first() else {
        return Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
    };
    let (mut x0, mut y0, mut x1, mut y1) = (first.0, first.1, first.0, first.1);
    for p in points {
        x0 = x0.min(p.0);
        y0 = y0.min(p.1);
        x1 = x1.max(p.0);
        y1 = y1.max(p.1);
    }
    Rect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    }
}

/// `r` grown by `by` on every side.
fn grown(r: Rect, by: f32) -> Rect {
    Rect {
        x: r.x - by,
        y: r.y - by,
        w: r.w + 2.0 * by,
        h: r.h + 2.0 * by,
    }
}

/// The handles a selected shape shows, in picture pixels, each with the
/// handle a drag on it moves: the two ends of a line or arrow, the four
/// corners of a box, circle or blur. Other shapes only move.
pub fn handles(shape: &Shape) -> Vec<(Handle, (f32, f32))> {
    match &shape.kind {
        ShapeKind::Arrow { from, to } | ShapeKind::Line { from, to } => {
            vec![(Handle::Start, *from), (Handle::End, *to)]
        }
        ShapeKind::Box { rect } | ShapeKind::Circle { rect } | ShapeKind::Blur { rect } => {
            let r = rect.normalized();
            (0..4u8).map(|i| (Handle::Corner(i), r.corner(i))).collect()
        }
        _ => Vec::new(),
    }
}

/// The topmost shape under `p` and the handle there, with `tol` picture
/// pixels of slack: as [`Document::hit`](vento_core::markup::doc::Document::hit),
/// but a text label hits within its real size.
pub fn hit(
    shapes: &[Shape],
    p: (f32, f32),
    tol: f32,
    unit: f32,
    text_size: TextSize<'_>,
) -> Option<(u64, Handle)> {
    shapes.iter().rev().find_map(|s| {
        let handle = match &s.kind {
            ShapeKind::Text { .. } => shape_bounds(s, unit, text_size)
                .contains(p, tol)
                .then_some(Handle::Move),
            _ => s.hit_scaled(p, tol, unit),
        };
        handle.map(|h| (s.id, h))
    })
}

/// The tool a plain key picks (spec 3.2): V Select, C Crop, B Brush, A Arrow,
/// R Box, O Circle, L Line, N Step, T Text, X Blur.
pub fn tool_for_key(c: char) -> Option<Tool> {
    Some(match c.to_ascii_lowercase() {
        'v' => Tool::Select,
        'c' => Tool::Crop,
        'b' => Tool::Brush,
        'a' => Tool::Arrow,
        'r' => Tool::Box,
        'o' => Tool::Circle,
        'l' => Tool::Line,
        'n' => Tool::Step,
        't' => Tool::Text,
        'x' => Tool::Blur,
        _ => return None,
    })
}

/// The line width a plain key picks: 1 thin, 2 medium, 3 thick.
pub fn width_for_key(c: char) -> Option<u8> {
    match c {
        '1' => Some(0),
        '2' => Some(1),
        '3' => Some(2),
        _ => None,
    }
}

/// The footer's edit count: "1 edit", "6 edits".
pub fn edits_text(n: usize) -> String {
    trn("{n} edit", "{n} edits", n as u64)
}

/// The footer's text: the edit count and, with a background, the saved
/// picture's size: "6 edits · 1112 × 712 px". `size` is the frame's width
/// and height in pixels.
pub fn footer_text(edits: usize, size: Option<(u32, u32)>) -> String {
    let edits = edits_text(edits);
    match size {
        None => edits,
        Some((w, h)) => fill(
            &tr("{edits} · {w} × {h} px"),
            &[
                ("edits", &edits),
                ("w", &w.to_string()),
                ("h", &h.to_string()),
            ],
        ),
    }
}

/// The window's title: "Markup — shot.png".
pub fn title_text(name: &str) -> String {
    fill(&tr("Markup — {name}"), &[("name", name)])
}

/// The crop the Crop tool's rectangle `draft` makes on a picture of
/// `size` pixels: none when it holds the whole picture, to within half a
/// pixel.
pub fn crop_of(draft: Rect, size: (u32, u32)) -> Option<Rect> {
    let r = draft.normalized();
    let (w, h) = (size.0 as f32, size.1 as f32);
    let whole = r.x <= 0.5 && r.y <= 0.5 && r.x + r.w >= w - 0.5 && r.y + r.h >= h - 0.5;
    (!whole).then_some(draft)
}

/// Whether a window holds work its document does not have yet: words
/// typed in a label not yet ended (`typed`, when one is being typed), or a
/// Crop tool rectangle (`draft`) that would change the `applied` crop of a
/// picture of `size` pixels. Closing and quitting ask about it as about
/// any edit.
pub fn unfinished_edit(
    typed: Option<&str>,
    draft: Option<Rect>,
    applied: Option<Rect>,
    size: (u32, u32),
) -> bool {
    typed.is_some_and(|t| !t.trim().is_empty())
        || draft.is_some_and(|d| crop_of(d, size) != applied)
}

/// What a press with the Crop tool grabs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CropGrab {
    /// A new rectangle from this corner.
    New((f32, f32)),
    /// A corner of the rectangle (as [`Rect::corner`]); the opposite one
    /// stays.
    Corner(u8),
    /// The whole rectangle, last at this point.
    Move((f32, f32)),
}

/// What a press at `p` grabs of the crop rectangle `draft`: a corner within
/// `reach`, the inside, or (outside, or with no rectangle) a new one.
pub fn crop_grab(draft: Option<Rect>, p: (f32, f32), reach: f32) -> CropGrab {
    let Some(r) = draft.map(Rect::normalized) else {
        return CropGrab::New(p);
    };
    let near = |c: (f32, f32)| (c.0 - p.0).hypot(c.1 - p.1) <= reach;
    if let Some(i) = (0..4u8).find(|&i| near(r.corner(i))) {
        return CropGrab::Corner(i);
    }
    if r.contains(p, 0.0) {
        CropGrab::Move(p)
    } else {
        CropGrab::New(p)
    }
}

/// The crop rectangle after the pointer moved to `p` with `grab`, and the
/// grab for the next move (a dragged corner that crosses the opposite one
/// becomes another corner). `bounds` is the picture: a moved rectangle
/// stays inside it.
pub fn crop_dragged(
    draft: Option<Rect>,
    grab: CropGrab,
    p: (f32, f32),
    bounds: (f32, f32),
) -> (Rect, CropGrab) {
    match (grab, draft.map(Rect::normalized)) {
        (CropGrab::Corner(i), Some(r)) => {
            let o = r.corner((i + 2) % 4);
            let next = Rect {
                x: p.0,
                y: p.1,
                w: o.0 - p.0,
                h: o.1 - p.1,
            };
            let corner = match (p.0 < o.0, p.1 < o.1) {
                (true, true) => 0,
                (false, true) => 1,
                (false, false) => 2,
                (true, false) => 3,
            };
            (next.normalized(), CropGrab::Corner(corner))
        }
        (CropGrab::Move(last), Some(r)) => {
            let x = (r.x + p.0 - last.0).clamp(0.0, (bounds.0 - r.w).max(0.0));
            let y = (r.y + p.1 - last.1).clamp(0.0, (bounds.1 - r.h).max(0.0));
            (Rect { x, y, ..r }, CropGrab::Move(p))
        }
        _ => {
            let anchor = match grab {
                CropGrab::New(a) => a,
                _ => p,
            };
            let r = Rect {
                x: anchor.0,
                y: anchor.1,
                w: p.0 - anchor.0,
                h: p.1 - anchor.1,
            };
            (r.normalized(), CropGrab::New(anchor))
        }
    }
}

#[cfg(test)]
mod tests {
    use vento_core::markup::background::Frame;
    use vento_core::markup::color::Rgba;
    use vento_core::markup::mosaic::PixelRect;

    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-3
    }

    fn style() -> Style {
        Style {
            color: Rgba::from_hex("#ff6a1a").expect("a colour"),
            opacity: 100,
            width_ix: 1,
        }
    }

    #[test]
    fn fit_scale_keeps_ratio() {
        let s = fit_scale((2880, 1800), (1000.0, 546.0));
        assert!(close(s, (1000.0f32 / 2880.0).min(546.0 / 1800.0)));
        // The picture fits, its ratio kept.
        assert!(2880.0 * s <= 1000.0 + 1e-3 && 1800.0 * s <= 546.0 + 1e-3);
    }

    #[test]
    fn display_scale_never_enlarges() {
        assert_eq!(display_scale((200, 100), (1000.0, 600.0)), 1.0);
        assert!(display_scale((2880, 1800), (1000.0, 600.0)) < 1.0);
        assert!(close(render_scale(0.4, 2.0), 0.8));
        assert_eq!(render_scale(0.8, 2.0), 1.0);
        assert!(close(render_scale(0.4, f32::NAN), 0.4));
    }

    #[test]
    fn window_size_clamps() {
        assert_eq!(window_size((400, 300), (1440.0, 900.0)), (1040.0, 700.0));
        let (w, h) = window_size((5000, 3000), (1440.0, 900.0));
        assert!(w <= 1440.0 * 0.85 && h <= 900.0 * 0.85, "{w} × {h}");
        assert!(w >= MIN_W && h >= MIN_H);
        // A screen smaller than the minimum still holds the window, and
        // the window is no smaller than it lets itself be.
        for screen in [(1000.0, 600.0), (1280.0, 720.0), (1024.0, 740.0)] {
            for picture in [(5000, 3000), (400, 300), (300, 4000)] {
                let (w, h) = window_size(picture, screen);
                let (min_w, min_h) = min_size(screen);
                assert!(w <= screen.0 && h <= screen.1, "{w} × {h} on {screen:?}");
                assert!(w >= min_w && h >= min_h, "{w} × {h} on {screen:?}");
            }
        }
    }

    #[test]
    fn min_size_fits_the_work_area() {
        assert_eq!(min_size((1440.0, 900.0)), (MIN_W, MIN_H));
        assert_eq!(min_size((1280.0, 720.0)), (MIN_W, 684.0));
        assert_eq!(min_size((1024.0, 740.0)), (972.0, MIN_H));
        assert_eq!(min_size((1000.0, 600.0)), (950.0, 570.0));
        assert_eq!(min_size((0.0, 0.0)), (1.0, 1.0));
    }

    #[test]
    fn typed_words_and_an_unapplied_crop_are_edits() {
        let size = (800, 600);
        let whole = Rect {
            x: 0.0,
            y: 0.0,
            w: 800.0,
            h: 600.0,
        };
        let part = Rect {
            x: 10.0,
            y: 10.0,
            w: 300.0,
            h: 200.0,
        };
        assert!(!unfinished_edit(None, None, None, size));
        // Words being typed, not only spaces.
        assert!(unfinished_edit(Some("Upgrade"), None, None, size));
        assert!(!unfinished_edit(Some(" \n"), None, None, size));
        // A crop rectangle drawn and not applied.
        assert!(unfinished_edit(None, Some(part), None, size));
        // The Crop tool showing what is already applied is no edit, nor is
        // the whole picture with no crop.
        assert!(!unfinished_edit(None, Some(part), Some(part), size));
        assert!(!unfinished_edit(None, Some(whole), None, size));
        // Back to the whole picture from a crop is one.
        assert!(unfinished_edit(None, Some(whole), Some(part), size));
    }

    #[test]
    fn crop_of_the_whole_picture_is_none() {
        let size = (800, 600);
        let r = |x, y, w, h| Rect { x, y, w, h };
        assert_eq!(crop_of(r(0.2, 0.0, 799.9, 600.0), size), None);
        assert_eq!(crop_of(r(800.0, 600.0, -800.0, -600.0), size), None);
        let part = r(1.0, 0.0, 799.0, 600.0);
        assert_eq!(crop_of(part, size), Some(part));
    }

    #[test]
    fn invisible_shapes_are_not_added() {
        let rect = |w, h| Rect {
            x: 10.0,
            y: 10.0,
            w,
            h,
        };
        let kinds: [fn(Rect) -> ShapeKind; 3] = [
            |r| ShapeKind::Box { rect: r },
            |r| ShapeKind::Circle { rect: r },
            |r| ShapeKind::Blur { rect: r },
        ];
        for kind in kinds {
            assert!(!shows(&kind(rect(0.0, 0.0))));
            assert!(!shows(&kind(rect(1.5, 1.5))));
            // Flat in one direction: no area to draw.
            assert!(!shows(&kind(rect(40.0, 0.0))));
            assert!(!shows(&kind(rect(0.5, 40.0))));
            assert!(shows(&kind(rect(2.0, 2.0))));
            assert!(shows(&kind(rect(40.0, 30.0))));
        }
        let line = |to| ShapeKind::Line {
            from: (10.0, 10.0),
            to,
        };
        let arrow = |to| ShapeKind::Arrow {
            from: (10.0, 10.0),
            to,
        };
        assert!(!shows(&line((10.0, 10.0))));
        assert!(!shows(&arrow((11.0, 11.0))));
        assert!(shows(&line((12.0, 10.0))));
        assert!(shows(&arrow((10.0, 40.0))));
        // A brush dot shows (its round end).
        let dot = ShapeKind::Stroke {
            brush: Brush::Pen,
            points: vec![(10.0, 10.0)],
        };
        assert!(shows(&dot));
    }

    #[test]
    fn pointer_maps_to_picture() {
        let place = Placement {
            frame: Frame {
                width: 1200,
                height: 800,
                pic_x: 100,
                pic_y: 50,
            },
            crop: PixelRect {
                x: 300,
                y: 200,
                w: 1000,
                h: 700,
            },
        };
        // 0.5 points per pixel: (60, 40) points is (120, 80) in the frame,
        // (20, 30) into the picture's shown part, so (320, 230) in it.
        let p = to_picture(&place, 0.5, (60.0, 40.0));
        assert!(close(p.0, 320.0) && close(p.1, 230.0), "{p:?}");
        let back = to_points(&place, 0.5, p);
        assert!(close(back.0, 60.0) && close(back.1, 40.0));
    }

    #[test]
    fn one_picture_toast_text_says_the_rest_were_skipped() {
        assert_eq!(
            one_picture_toast_text(3).as_deref(),
            Some("Markup opens one picture at a time")
        );
        assert_eq!(one_picture_toast_text(1), None);
        assert_eq!(one_picture_toast_text(0), None);
    }

    #[test]
    fn an_unchanged_style_is_no_edit() {
        let mut doc = Document::new(1000, 1000);
        let id = doc.add(
            ShapeKind::Line {
                from: (0.0, 0.0),
                to: (10.0, 10.0),
            },
            style(),
        );
        let before = doc.edit_count();
        let same = style().color;
        assert!(!restyle_if_changed(&mut doc, id, |s| Style {
            color: same,
            ..s
        }));
        assert!(!restyle_if_changed(&mut doc, id, |s| Style {
            opacity: 100,
            ..s
        }));
        assert!(!restyle_if_changed(&mut doc, 999, |s| s));
        assert_eq!(doc.edit_count(), before, "no step for what is already so");
        let blue = Rgba::from_hex("#0a84ff").expect("a colour");
        assert!(restyle_if_changed(&mut doc, id, |s| Style {
            color: blue,
            ..s
        }));
        assert_eq!(doc.edit_count(), before + 1);
        assert_eq!(doc.shapes()[0].style.color, blue);
    }

    #[test]
    fn a_width_change_during_a_drag_is_its_own_step() {
        let mut doc = Document::new(1000, 1000);
        let id = doc.add(
            ShapeKind::Line {
                from: (0.0, 0.0),
                to: (10.0, 10.0),
            },
            style(),
        );
        // A move under way, its release not yet seen, then the 3 key.
        doc.begin_gesture();
        doc.move_by(id, 20.0, 0.0);
        own_step(&mut doc, |doc| {
            doc.restyle(
                id,
                Style {
                    width_ix: 2,
                    ..style()
                },
            )
        });
        assert_eq!(doc.edit_count(), 3, "add, move, width");
        assert!(doc.undo());
        assert_eq!(doc.shapes()[0].style.width_ix, 1);
        assert_eq!(
            doc.shapes()[0].kind,
            ShapeKind::Line {
                from: (20.0, 0.0),
                to: (30.0, 10.0),
            },
            "the move stays"
        );
    }

    #[test]
    fn decode_errors_say_why() {
        assert_eq!(
            decode_error_text(&DecodeError::TooLarge { pixels: 50_000_000 }).as_deref(),
            Some("This picture is too large to mark up")
        );
        for e in [DecodeError::NotAnImage, DecodeError::Unsupported] {
            assert_eq!(
                decode_error_text(&e).as_deref(),
                Some("Markup can't open this picture")
            );
        }
        assert_eq!(decode_error_text(&DecodeError::Io("gone".into())), None);
    }

    #[test]
    fn the_first_picture_opens() {
        let paths = vec![
            PathBuf::from("/a/notes.txt"),
            PathBuf::from("/a/shot.png"),
            PathBuf::from("/a/two.jpg"),
        ];
        assert_eq!(pick_picture(&paths), Some(&paths[1]));
        assert_eq!(picture_count(&paths), 2);
        let other = vec![PathBuf::from("/a/notes.txt")];
        assert_eq!(pick_picture(&other), Some(&other[0]));
        assert_eq!(picture_count(&other), 1);
        assert_eq!(pick_picture(&[]), None);
    }

    #[test]
    fn shift_snaps_lines_and_squares_boxes() {
        let p = snap_45((0.0, 0.0), (10.0, 1.0));
        assert!(close(p.1, 0.0) && close(p.0, 101.0f32.sqrt()));
        let p = snap_45((0.0, 0.0), (10.0, 9.0));
        assert!(close(p.0, p.1));
        assert_eq!(square((10.0, 10.0), (0.0, 30.0)), (-10.0, 30.0));
        let Some(ShapeKind::Box { rect }) =
            drawn_kind(Tool::Box, Brush::Pen, (10.0, 10.0), (40.0, 20.0), &[], true)
        else {
            panic!("a box");
        };
        assert_eq!((rect.w, rect.h), (30.0, 30.0));
        assert_eq!(
            drawn_kind(Tool::Step, Brush::Pen, (0.0, 0.0), (1.0, 1.0), &[], false),
            None
        );
    }

    #[test]
    fn a_dragged_box_is_stored_normalized() {
        let Some(ShapeKind::Blur { rect }) = drawn_kind(
            Tool::Blur,
            Brush::Pen,
            (40.0, 40.0),
            (10.0, 20.0),
            &[],
            false,
        ) else {
            panic!("a blur");
        };
        assert_eq!(
            rect,
            Rect {
                x: 10.0,
                y: 20.0,
                w: 30.0,
                h: 20.0
            }
        );
    }

    #[test]
    fn the_draft_is_drawn_where_the_shape_will_be() {
        let double = |p: (f32, f32)| (p.0 * 2.0, p.1 * 2.0);
        let line = ShapeKind::Line {
            from: (1.0, 2.0),
            to: (3.0, 4.0),
        };
        assert_eq!(draft_path(&line, 2.0, 1.0, &double), "M 2.0 4.0 L 6.0 8.0");
        let boxed = ShapeKind::Box {
            rect: Rect {
                x: 0.0,
                y: 0.0,
                w: 10.0,
                h: 5.0,
            },
        };
        assert_eq!(
            draft_path(&boxed, 2.0, 1.0, &double),
            "M 0.0 0.0 L 20.0 0.0 L 20.0 10.0 L 0.0 10.0 Z"
        );
        // An arrow's head: three more points after the shaft, the tip in
        // the middle.
        let arrow = ShapeKind::Arrow {
            from: (0.0, 0.0),
            to: (100.0, 0.0),
        };
        let path = draft_path(&arrow, 2.0, 1.0, &|p| p);
        assert!(path.starts_with("M 0.0 0.0 L 100.0 0.0 M "), "{path}");
        assert!(path.contains("L 100.0 0.0 L "), "{path}");
        assert_eq!(
            draft_path(&ShapeKind::Step { at: (1.0, 1.0) }, 2.0, 1.0, &|p| p),
            ""
        );
        // A highlighter previews wide, see-through and flat.
        let (w, alpha, round) = draft_look(
            &ShapeKind::Stroke {
                brush: Brush::Highlighter,
                points: vec![],
            },
            2.0,
            1.0,
        );
        assert!(w >= 12.0 && alpha < 1.0 && !round);
    }

    #[test]
    fn handles_follow_the_shape() {
        let line = Shape {
            id: 1,
            kind: ShapeKind::Line {
                from: (1.0, 2.0),
                to: (3.0, 4.0),
            },
            style: style(),
        };
        assert_eq!(
            handles(&line),
            vec![(Handle::Start, (1.0, 2.0)), (Handle::End, (3.0, 4.0))]
        );
        let step = Shape {
            id: 2,
            kind: ShapeKind::Step { at: (5.0, 5.0) },
            style: style(),
        };
        assert!(handles(&step).is_empty());
    }

    #[test]
    fn text_hits_within_its_real_size() {
        let label = Shape {
            id: 7,
            kind: ShapeKind::Text {
                at: (100.0, 100.0),
                text: "a".into(),
            },
            style: style(),
        };
        let size = |_: &str| (300.0, 40.0);
        // Far past what the estimate gives one letter, inside the real box.
        assert_eq!(
            hit(
                std::slice::from_ref(&label),
                (380.0, 120.0),
                1.0,
                1.0,
                &size
            ),
            Some((7, Handle::Move))
        );
        assert_eq!(
            hit(&[label], (420.0, 120.0), 1.0, 1.0, &size),
            None,
            "outside it"
        );
    }

    #[test]
    fn keys_pick_tools_and_widths() {
        assert_eq!(tool_for_key('v'), Some(Tool::Select));
        assert_eq!(tool_for_key('X'), Some(Tool::Blur));
        assert_eq!(tool_for_key('n'), Some(Tool::Step));
        assert_eq!(tool_for_key('q'), None);
        assert_eq!(width_for_key('1'), Some(0));
        assert_eq!(width_for_key('3'), Some(2));
        assert_eq!(width_for_key('4'), None);
    }

    #[test]
    fn crop_corners_move_and_new_rectangles() {
        let r = Rect {
            x: 10.0,
            y: 10.0,
            w: 100.0,
            h: 50.0,
        };
        assert_eq!(crop_grab(Some(r), (12.0, 11.0), 6.0), CropGrab::Corner(0));
        assert_eq!(
            crop_grab(Some(r), (50.0, 30.0), 6.0),
            CropGrab::Move((50.0, 30.0))
        );
        assert_eq!(
            crop_grab(Some(r), (300.0, 300.0), 6.0),
            CropGrab::New((300.0, 300.0))
        );
        assert_eq!(crop_grab(None, (1.0, 1.0), 6.0), CropGrab::New((1.0, 1.0)));
        // The bottom-right corner dragged past the top-left becomes it.
        let (next, grab) = crop_dragged(Some(r), CropGrab::Corner(2), (0.0, 0.0), (500.0, 500.0));
        assert_eq!(
            next,
            Rect {
                x: 0.0,
                y: 0.0,
                w: 10.0,
                h: 10.0
            }
        );
        assert_eq!(grab, CropGrab::Corner(0));
        // A move stays inside the picture.
        let (moved, _) = crop_dragged(
            Some(r),
            CropGrab::Move((50.0, 30.0)),
            (-500.0, 30.0),
            (500.0, 500.0),
        );
        assert_eq!(moved.x, 0.0);
        let (fresh, _) = crop_dragged(
            None,
            CropGrab::New((40.0, 40.0)),
            (20.0, 60.0),
            (500.0, 500.0),
        );
        assert_eq!(
            fresh,
            Rect {
                x: 20.0,
                y: 40.0,
                w: 20.0,
                h: 20.0
            }
        );
    }

    #[test]
    fn footer_and_title_texts() {
        assert_eq!(edits_text(1), "1 edit");
        assert_eq!(edits_text(6), "6 edits");
        assert_eq!(title_text("shot.png"), "Markup — shot.png");
        assert_eq!(footer_text(1, None), "1 edit");
        assert_eq!(footer_text(6, Some((1112, 712))), "6 edits · 1112 × 712 px");
    }
}
