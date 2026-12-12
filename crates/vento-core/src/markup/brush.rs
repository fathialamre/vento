//! Freehand strokes: smoothing the sampled points and how each brush looks
//! (spec 9.4). Sizes are picture pixels worked out from reference units.

use tiny_skia::LineCap;

use super::shape::Brush;

/// Share of the colour a Neon glow keeps.
pub const NEON_GLOW_ALPHA: f32 = 0.6;
/// Radii of the two Neon glows, in reference units.
pub const NEON_GLOWS: [f32; 2] = [3.0, 8.0];

/// How a brush paints a stroke.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Line width in picture pixels.
    pub width: f32,
    /// The brush's own opacity, 0..=1; the shape's opacity multiplies it.
    pub alpha: f32,
    /// Round or flat ends.
    pub cap: LineCap,
    /// On and off lengths in picture pixels, for a broken line.
    pub dash: Option<[f32; 2]>,
    /// Glow radii in picture pixels, drawn under the line.
    pub glow: Option<[f32; 2]>,
}

/// The look of `brush` for a base width of `w` picture pixels when one
/// reference unit is `unit` pixels: Pen `w`, round; Marker `2.4w`, round;
/// Highlighter `max(12 units, 3w)`, flat, 35%; Pencil `max(1.5 units,
/// 0.7w)`, broken, 85%; Neon `w`, round, with glows of 3 and 8 units.
pub fn look(brush: Brush, w: f32, unit: f32) -> Look {
    let plain = Look {
        width: w,
        alpha: 1.0,
        cap: LineCap::Round,
        dash: None,
        glow: None,
    };
    match brush {
        Brush::Pen => plain,
        Brush::Marker => Look {
            width: 2.4 * w,
            ..plain
        },
        Brush::Highlighter => Look {
            width: (12.0 * unit).max(3.0 * w),
            alpha: 0.35,
            cap: LineCap::Butt,
            ..plain
        },
        Brush::Pencil => Look {
            width: (1.5 * unit).max(0.7 * w),
            alpha: 0.85,
            cap: LineCap::Butt,
            dash: Some([2.0 * unit, 1.4 * unit]),
            ..plain
        },
        Brush::Neon => Look {
            glow: Some(NEON_GLOWS.map(|r| r * unit)),
            ..plain
        },
    }
}

/// Smooths a freehand stroke with two passes of Chaikin's corner cutting.
/// The first and last points stay where they are; fewer than three points
/// come back unchanged.
pub fn smooth(points: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let mut out = points.to_vec();
    if out.len() < 3 {
        return out;
    }
    for _ in 0..2 {
        let mut next = Vec::with_capacity(out.len() * 2);
        next.push(out[0]);
        for pair in out.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            next.push((0.75 * a.0 + 0.25 * b.0, 0.75 * a.1 + 0.25 * b.1));
            next.push((0.25 * a.0 + 0.75 * b.0, 0.25 * a.1 + 0.75 * b.1));
        }
        next.push(out[out.len() - 1]);
        out = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smooth_keeps_the_end_points() {
        let pts = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (20.0, 10.0)];
        let s = smooth(&pts);
        assert_eq!(s.first(), Some(&(0.0, 0.0)));
        assert_eq!(s.last(), Some(&(20.0, 10.0)));
        // Each pass turns n points into 2(n - 1) + 2.
        assert_eq!(s.len(), 2 * (2 * (4 - 1) + 2 - 1) + 2);
    }

    #[test]
    fn smooth_cuts_corners() {
        let s = smooth(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]);
        // The sharp corner at (10, 0) is gone.
        assert!(!s.contains(&(10.0, 0.0)));
        // Every point stays inside the original hull.
        assert!(
            s.iter()
                .all(|p| (0.0..=10.0).contains(&p.0) && (0.0..=10.0).contains(&p.1))
        );
    }

    #[test]
    fn smooth_leaves_short_strokes_alone() {
        assert!(smooth(&[]).is_empty());
        assert_eq!(smooth(&[(1.0, 2.0)]), vec![(1.0, 2.0)]);
        assert_eq!(
            smooth(&[(1.0, 2.0), (3.0, 4.0)]),
            vec![(1.0, 2.0), (3.0, 4.0)]
        );
    }

    #[test]
    fn brush_looks_follow_the_spec() {
        // Medium (4 units) on a 2000 px picture: w = 8 px, unit = 2 px.
        let (w, unit) = (8.0, 2.0);
        let pen = look(Brush::Pen, w, unit);
        assert_eq!((pen.width, pen.alpha, pen.cap), (8.0, 1.0, LineCap::Round));
        assert!((look(Brush::Marker, w, unit).width - 19.2).abs() < 1e-4);
        let hi = look(Brush::Highlighter, w, unit);
        assert_eq!((hi.width, hi.alpha, hi.cap), (24.0, 0.35, LineCap::Butt));
        // Thin lines still get a highlighter at least 12 units wide.
        assert_eq!(look(Brush::Highlighter, 4.0, unit).width, 24.0);
        let pencil = look(Brush::Pencil, w, unit);
        assert!((pencil.width - 5.6).abs() < 1e-4);
        assert_eq!(pencil.alpha, 0.85);
        assert_eq!(pencil.dash, Some([4.0, 2.8]));
        assert_eq!(look(Brush::Pencil, 2.0, unit).width, 3.0);
        let neon = look(Brush::Neon, w, unit);
        assert_eq!((neon.width, neon.glow), (8.0, Some([6.0, 16.0])));
    }
}
