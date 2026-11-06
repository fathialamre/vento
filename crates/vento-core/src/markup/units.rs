//! Reference units. Sizes are stored relative to the picture so the same
//! document looks the same on any picture or view scale.

/// Line widths in reference units: Thin, Medium, Thick.
pub const WIDTHS: [f32; 3] = [2.0, 4.0, 7.0];

/// Picture pixels in one reference unit for a picture whose longer side
/// is `long_side` pixels (1 unit = `long_side / 1000`).
pub fn unit_px(long_side: u32) -> f32 {
    long_side as f32 / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_px_scales() {
        assert!((unit_px(2880) - 2.88).abs() < 1e-6);
    }

    #[test]
    fn widths_are_thin_medium_thick() {
        assert_eq!(WIDTHS, [2.0, 4.0, 7.0]);
    }
}
