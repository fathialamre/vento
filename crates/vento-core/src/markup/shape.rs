//! Shapes: everything that can be drawn on a picture, in picture pixels,
//! and the hit-testing the editor uses to select and drag them.

use super::color::Rgba;
use super::units::WIDTHS;

/// Radius of a numbered step badge, in reference units.
pub const STEP_RADIUS: f32 = 14.0;
/// Text size used to estimate a label's bounds, in reference units.
pub const TEXT_SIZE: f32 = 32.0;
/// Average glyph advance as a fraction of the text size (bounds estimate).
pub const TEXT_ADVANCE: f32 = 0.55;
/// Line height as a fraction of the text size (bounds estimate).
pub const TEXT_LINE: f32 = 1.2;

/// A pen type for freehand strokes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Brush {
    /// Plain solid line.
    Pen,
    /// Thick, slightly translucent marker.
    Marker,
    /// Wide, see-through highlighter.
    Highlighter,
    /// Textured pencil line.
    Pencil,
    /// Line with a glowing halo.
    Neon,
}

impl Brush {
    /// Every brush, in toolbar order.
    pub const ALL: [Brush; 5] = [
        Brush::Pen,
        Brush::Marker,
        Brush::Highlighter,
        Brush::Pencil,
        Brush::Neon,
    ];

    /// The brush's settings key: `"pen"`, `"marker"`, `"highlighter"`,
    /// `"pencil"` or `"neon"`.
    pub fn key(self) -> &'static str {
        match self {
            Brush::Pen => "pen",
            Brush::Marker => "marker",
            Brush::Highlighter => "highlighter",
            Brush::Pencil => "pencil",
            Brush::Neon => "neon",
        }
    }

    /// The brush with the given settings key, if there is one.
    pub fn from_key(key: &str) -> Option<Brush> {
        Brush::ALL.into_iter().find(|b| b.key() == key)
    }
}

/// An axis-aligned rectangle in picture pixels. `w` and `h` may be negative
/// in raw input (a drag leftwards or upwards); [`Rect::normalized`] flips
/// them positive, and the document always stores shape rectangles that way.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    /// Left edge (of the first corner).
    pub x: f32,
    /// Top edge (of the first corner).
    pub y: f32,
    /// Width, negative when the rectangle was dragged leftwards.
    pub w: f32,
    /// Height, negative when the rectangle was dragged upwards.
    pub h: f32,
}

impl Rect {
    /// The same rectangle with non-negative width and height.
    pub fn normalized(self) -> Rect {
        Rect {
            x: if self.w < 0.0 {
                self.x + self.w
            } else {
                self.x
            },
            y: if self.h < 0.0 {
                self.y + self.h
            } else {
                self.y
            },
            w: self.w.abs(),
            h: self.h.abs(),
        }
    }

    /// Corner `i`: 0 is `(x, y)`, 1 `(x + w, y)`, 2 `(x + w, y + h)`,
    /// 3 `(x, y + h)`. For a normalized rectangle (what the document
    /// stores) that is top-left, top-right, bottom-right, bottom-left. Other
    /// values of `i` count as 3.
    pub fn corner(&self, i: u8) -> (f32, f32) {
        match i {
            0 => (self.x, self.y),
            1 => (self.x + self.w, self.y),
            2 => (self.x + self.w, self.y + self.h),
            _ => (self.x, self.y + self.h),
        }
    }

    /// Whether `p` lies inside the rectangle grown by `margin` on every side.
    pub fn contains(&self, p: (f32, f32), margin: f32) -> bool {
        let r = self.normalized();
        p.0 >= r.x - margin
            && p.0 <= r.x + r.w + margin
            && p.1 >= r.y - margin
            && p.1 <= r.y + r.h + margin
    }
}

/// How a shape looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// Stroke or fill colour; its own alpha is ignored in favour of `opacity`.
    pub color: Rgba,
    /// Opacity in percent, 10..=100.
    pub opacity: u8,
    /// Index into [`WIDTHS`]: 0 thin, 1 medium, 2 thick.
    pub width_ix: u8,
}

impl Style {
    /// The style with `opacity` forced into 10..=100 and `width_ix` into 0..=2.
    pub fn clamped(self) -> Style {
        Style {
            opacity: self.opacity.clamp(10, 100),
            width_ix: self.width_ix.min(2),
            ..self
        }
    }

    /// Line width in picture pixels when one reference unit is `unit` pixels.
    pub fn width_px(&self, unit: f32) -> f32 {
        WIDTHS[self.width_ix.min(2) as usize] * unit
    }
}

/// What a shape is. All coordinates are picture pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum ShapeKind {
    /// A freehand stroke through `points`.
    Stroke {
        /// The pen the stroke was drawn with.
        brush: Brush,
        /// Sampled points, in drawing order.
        points: Vec<(f32, f32)>,
    },
    /// A line with an arrow head at `to`.
    Arrow {
        /// Tail.
        from: (f32, f32),
        /// Head.
        to: (f32, f32),
    },
    /// A plain straight line.
    Line {
        /// First end.
        from: (f32, f32),
        /// Second end.
        to: (f32, f32),
    },
    /// A rectangle outline.
    Box {
        /// Its bounds.
        rect: Rect,
    },
    /// An ellipse outline inscribed in `rect`.
    Circle {
        /// Its bounds.
        rect: Rect,
    },
    /// A numbered badge; the number comes from drawing order.
    Step {
        /// Centre of the badge.
        at: (f32, f32),
    },
    /// A text label.
    Text {
        /// Top-left corner of the label.
        at: (f32, f32),
        /// The words, `\n` between lines.
        text: String,
    },
    /// A rectangle whose content is pixelated.
    Blur {
        /// The area to hide.
        rect: Rect,
    },
}

/// Which part of a shape a point touches, and so what a drag does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    /// The body: dragging moves the whole shape.
    Move,
    /// The first end of a line or arrow.
    Start,
    /// The second end of a line or arrow.
    End,
    /// Corner of a rectangle or ellipse: 0 top-left, 1 top-right, 2
    /// bottom-right, 3 bottom-left of the normalized rectangle.
    Corner(u8),
}

/// A shape in the document.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Unique within the document and never reused.
    pub id: u64,
    /// What it is.
    pub kind: ShapeKind,
    /// How it looks.
    pub style: Style,
}

impl Shape {
    /// Hit-test `p` against the shape on a picture whose reference unit is
    /// one pixel (a 1000 px long side). `tol` is the slack in picture pixels.
    /// See [`Shape::hit_scaled`].
    pub fn hit(&self, p: (f32, f32), tol: f32) -> Option<Handle> {
        self.hit_scaled(p, tol, 1.0)
    }

    /// Hit-test `p` where one reference unit is `unit` picture pixels (so
    /// stroke widths and badge sizes scale with the picture). Strokes and
    /// lines hit within `tol` plus half their width; rectangles and ellipses
    /// hit near the outline or inside; text, steps and blurs hit inside
    /// their bounds grown by `tol`. Endpoints and corners win over the body.
    pub fn hit_scaled(&self, p: (f32, f32), tol: f32, unit: f32) -> Option<Handle> {
        let half = self.style.width_px(unit) / 2.0;
        match &self.kind {
            ShapeKind::Stroke { points, .. } => {
                near_polyline(points, p, tol + half).then_some(Handle::Move)
            }
            ShapeKind::Arrow { from, to } | ShapeKind::Line { from, to } => {
                let reach = tol + half;
                if dist(p, *from) <= reach {
                    Some(Handle::Start)
                } else if dist(p, *to) <= reach {
                    Some(Handle::End)
                } else {
                    (dist_to_segment(p, *from, *to) <= reach).then_some(Handle::Move)
                }
            }
            ShapeKind::Box { rect } => hit_rect(rect, p, tol, half, false),
            ShapeKind::Circle { rect } => hit_rect(rect, p, tol, half, true),
            // A blur has no outline, so only the pointer slack counts.
            ShapeKind::Blur { rect } => hit_rect(rect, p, tol, 0.0, false),
            ShapeKind::Step { at } => {
                (dist(p, *at) <= STEP_RADIUS * unit + tol).then_some(Handle::Move)
            }
            ShapeKind::Text { at, text } => text_bounds(*at, text, unit)
                .contains(p, tol)
                .then_some(Handle::Move),
        }
    }
}

/// Distance between two points.
fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Distance from `p` to the segment `a`-`b` (to the point when `a == b`).
fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    if len2 == 0.0 {
        return dist(p, a);
    }
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    dist(p, (a.0 + t * dx, a.1 + t * dy))
}

/// Whether `p` is within `reach` of any segment of the polyline (or of the
/// point, for a one-point stroke).
fn near_polyline(points: &[(f32, f32)], p: (f32, f32), reach: f32) -> bool {
    match points {
        [] => false,
        [only] => dist(p, *only) <= reach,
        _ => points
            .windows(2)
            .any(|w| dist_to_segment(p, w[0], w[1]) <= reach),
    }
}

/// Hit-test a rectangle or the ellipse inscribed in it. A corner within
/// `tol + half` wins, then the body: the shape grown by `tol + half`.
fn hit_rect(rect: &Rect, p: (f32, f32), tol: f32, half: f32, ellipse: bool) -> Option<Handle> {
    let rect = &rect.normalized();
    let reach = tol + half;
    if let Some(i) = (0..4u8).find(|&i| dist(p, rect.corner(i)) <= reach) {
        return Some(Handle::Corner(i));
    }
    let inside = if ellipse {
        let r = rect.normalized();
        let (rx, ry) = (r.w / 2.0 + reach, r.h / 2.0 + reach);
        let (nx, ny) = (
            (p.0 - (r.x + r.w / 2.0)) / rx,
            (p.1 - (r.y + r.h / 2.0)) / ry,
        );
        nx * nx + ny * ny <= 1.0
    } else {
        rect.contains(p, reach)
    };
    inside.then_some(Handle::Move)
}

/// Estimated bounds of a label whose top-left is `at`. The real size comes
/// from the text renderer; this keeps selection working without fonts.
fn text_bounds(at: (f32, f32), text: &str, unit: f32) -> Rect {
    let size = TEXT_SIZE * unit;
    let lines = text.split('\n').count().max(1);
    let longest = text
        .split('\n')
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(0);
    Rect {
        x: at.0,
        y: at.1,
        w: (longest.max(1) as f32) * size * TEXT_ADVANCE,
        h: lines as f32 * size * TEXT_LINE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(width_ix: u8) -> Style {
        Style {
            color: Rgba::from_hex("#ff6a1a").unwrap(),
            opacity: 100,
            width_ix,
        }
    }

    fn shape(kind: ShapeKind) -> Shape {
        Shape {
            id: 1,
            kind,
            style: style(1),
        }
    }

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn brush_keys_round_trip() {
        for b in Brush::ALL {
            assert_eq!(Brush::from_key(b.key()), Some(b));
        }
        assert_eq!(Brush::Pen.key(), "pen");
        assert_eq!(Brush::Neon.key(), "neon");
        assert_eq!(Brush::from_key("crayon"), None);
    }

    #[test]
    fn rect_normalized_flips_negative_sides() {
        assert_eq!(
            rect(100.0, 80.0, -30.0, -20.0).normalized(),
            rect(70.0, 60.0, 30.0, 20.0)
        );
        assert_eq!(
            rect(1.0, 2.0, 3.0, 4.0).normalized(),
            rect(1.0, 2.0, 3.0, 4.0)
        );
    }

    #[test]
    fn rect_corners_are_clockwise_from_origin() {
        let r = rect(10.0, 20.0, 30.0, 40.0);
        assert_eq!(r.corner(0), (10.0, 20.0));
        assert_eq!(r.corner(1), (40.0, 20.0));
        assert_eq!(r.corner(2), (40.0, 60.0));
        assert_eq!(r.corner(3), (10.0, 60.0));
    }

    #[test]
    fn style_clamps_opacity_and_width() {
        let s = Style {
            opacity: 3,
            width_ix: 9,
            ..style(0)
        }
        .clamped();
        assert_eq!((s.opacity, s.width_ix), (10, 2));
        let s = Style {
            opacity: 200,
            ..style(0)
        }
        .clamped();
        assert_eq!(s.opacity, 100);
    }

    #[test]
    fn stroke_hits_near_any_segment() {
        let s = shape(ShapeKind::Stroke {
            brush: Brush::Pen,
            points: vec![(0.0, 0.0), (100.0, 0.0), (100.0, 100.0)],
        });
        assert_eq!(s.hit((50.0, 4.0), 3.0), Some(Handle::Move));
        assert_eq!(s.hit((103.0, 60.0), 3.0), Some(Handle::Move));
        assert_eq!(s.hit((50.0, 40.0), 3.0), None);
    }

    #[test]
    fn stroke_width_widens_the_hit_area() {
        let s = shape(ShapeKind::Stroke {
            brush: Brush::Pen,
            points: vec![(0.0, 0.0), (100.0, 0.0)],
        });
        // Medium is 4 units; at 5 px per unit half the line is 10 px.
        assert_eq!(s.hit_scaled((50.0, 12.0), 3.0, 5.0), Some(Handle::Move));
        assert_eq!(s.hit_scaled((50.0, 14.0), 3.0, 5.0), None);
    }

    #[test]
    fn single_point_stroke_hits_around_the_point() {
        let s = shape(ShapeKind::Stroke {
            brush: Brush::Pen,
            points: vec![(10.0, 10.0)],
        });
        assert_eq!(s.hit((12.0, 10.0), 3.0), Some(Handle::Move));
        assert_eq!(s.hit((40.0, 10.0), 3.0), None);
    }

    #[test]
    fn line_has_start_end_and_move() {
        let s = shape(ShapeKind::Line {
            from: (10.0, 10.0),
            to: (110.0, 10.0),
        });
        assert_eq!(s.hit((9.0, 11.0), 5.0), Some(Handle::Start));
        assert_eq!(s.hit((111.0, 9.0), 5.0), Some(Handle::End));
        assert_eq!(s.hit((60.0, 12.0), 5.0), Some(Handle::Move));
        assert_eq!(s.hit((60.0, 30.0), 5.0), None);
    }

    #[test]
    fn box_corners_beat_the_body() {
        let s = shape(ShapeKind::Box {
            rect: rect(10.0, 10.0, 100.0, 50.0),
        });
        assert_eq!(s.hit((11.0, 9.0), 5.0), Some(Handle::Corner(0)));
        assert_eq!(s.hit((109.0, 11.0), 5.0), Some(Handle::Corner(1)));
        assert_eq!(s.hit((110.0, 61.0), 5.0), Some(Handle::Corner(2)));
        assert_eq!(s.hit((10.0, 60.0), 5.0), Some(Handle::Corner(3)));
        assert_eq!(s.hit((60.0, 35.0), 5.0), Some(Handle::Move));
        assert_eq!(s.hit((60.0, 80.0), 5.0), None);
    }

    #[test]
    fn unnormalized_box_corners_are_the_visual_corners() {
        // Stored with negative sides: corners still read TL, TR, BR, BL.
        let s = shape(ShapeKind::Box {
            rect: rect(110.0, 60.0, -100.0, -50.0),
        });
        assert_eq!(s.hit((10.0, 10.0), 3.0), Some(Handle::Corner(0)));
        assert_eq!(s.hit((110.0, 60.0), 3.0), Some(Handle::Corner(2)));
        assert_eq!(s.hit((60.0, 35.0), 3.0), Some(Handle::Move));
    }

    #[test]
    fn circle_follows_the_ellipse_not_its_bounding_corners() {
        let s = shape(ShapeKind::Circle {
            rect: rect(0.0, 0.0, 100.0, 100.0),
        });
        assert_eq!(s.hit((50.0, 50.0), 3.0), Some(Handle::Move));
        assert_eq!(s.hit((50.0, 101.0), 3.0), Some(Handle::Move));
        // Inside the bounding box but outside the ellipse, away from corners.
        assert_eq!(s.hit((8.0, 8.0), 3.0), None);
        assert_eq!(s.hit((1.0, 1.0), 3.0), Some(Handle::Corner(0)));
    }

    #[test]
    fn step_hits_inside_its_badge() {
        let s = shape(ShapeKind::Step { at: (100.0, 100.0) });
        // Radius is 14 units; at 2 px per unit that is 28 px.
        assert_eq!(s.hit_scaled((120.0, 100.0), 3.0, 2.0), Some(Handle::Move));
        assert_eq!(s.hit_scaled((140.0, 100.0), 3.0, 2.0), None);
    }

    #[test]
    fn text_hits_inside_its_estimated_bounds() {
        let s = shape(ShapeKind::Text {
            at: (100.0, 100.0),
            text: "Hello".into(),
        });
        assert_eq!(s.hit((110.0, 110.0), 3.0), Some(Handle::Move));
        assert_eq!(s.hit((300.0, 110.0), 3.0), None);
        assert_eq!(s.hit((110.0, 300.0), 3.0), None);
    }

    #[test]
    fn blur_hits_inside_only() {
        let s = shape(ShapeKind::Blur {
            rect: rect(10.0, 10.0, 100.0, 50.0),
        });
        assert_eq!(s.hit((60.0, 35.0), 3.0), Some(Handle::Move));
        assert_eq!(s.hit((111.0, 61.0), 3.0), Some(Handle::Corner(2)));
        assert_eq!(s.hit((200.0, 35.0), 3.0), None);
    }
}
