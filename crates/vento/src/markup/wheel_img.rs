//! The picture of the colour wheel, drawn once per window.

use slint::{Rgba8Pixel, SharedPixelBuffer};
use vento_core::markup::color::wheel_pick;

/// The wheel as `size_px` square pixels: hue around it (0 degrees at the
/// top, growing clockwise), saturation from the centre outwards, brightness
/// full, and clear outside the circle. The rim fades over one pixel so it
/// does not show steps.
pub fn wheel(size_px: u32) -> SharedPixelBuffer<Rgba8Pixel> {
    let size = size_px.max(1);
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(size, size);
    let radius = size as f32 / 2.0;
    for (i, out) in buffer.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((i as u32 % size) as f32, (i as u32 / size) as f32);
        // The pixel's centre, from the wheel's.
        let (dx, dy) = (x + 0.5 - radius, y + 0.5 - radius);
        let edge = radius - dx.hypot(dy) + 0.5;
        if edge <= 0.0 {
            *out = Rgba8Pixel::new(0, 0, 0, 0);
            continue;
        }
        let c = wheel_pick(dx, dy, radius, 1.0).to_rgba(255);
        *out = Rgba8Pixel::new(c.r, c.g, c.b, (edge.min(1.0) * 255.0).round() as u8);
    }
    buffer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(buffer: &SharedPixelBuffer<Rgba8Pixel>, x: u32, y: u32) -> Rgba8Pixel {
        buffer.as_slice()[(y * buffer.width() + x) as usize]
    }

    #[test]
    fn wheel_image_top_pixel_is_red() {
        let size = 200;
        let w = wheel(size);
        let p = pixel(&w, size / 2, 2);
        assert_eq!(p.a, 255);
        assert_eq!(p.r, 255);
        assert!(p.g <= 12 && p.b <= 12, "{p:?}");
    }

    #[test]
    fn wheel_image_centre_is_white() {
        let size = 200;
        let w = wheel(size);
        let p = pixel(&w, size / 2, size / 2);
        assert_eq!(p.a, 255);
        assert!(p.r >= 250 && p.g >= 250 && p.b >= 250, "{p:?}");
    }

    #[test]
    fn wheel_image_outside_is_transparent() {
        let size = 200;
        let w = wheel(size);
        assert_eq!(pixel(&w, 0, 0).a, 0);
        assert_eq!(pixel(&w, size - 1, size - 1).a, 0);
        assert_eq!(pixel(&w, 0, size - 1).a, 0);
    }

    #[test]
    fn wheel_image_turns_clockwise_from_the_top() {
        let size = 200;
        let w = wheel(size);
        // Right (90 degrees) is chartreuse-ish: green high, blue low.
        let right = pixel(&w, size - 3, size / 2);
        assert!(right.g > 200 && right.b < 40, "{right:?}");
        // Bottom (180 degrees) is cyan: red low.
        let bottom = pixel(&w, size / 2, size - 3);
        assert!(
            bottom.r < 40 && bottom.g > 200 && bottom.b > 200,
            "{bottom:?}"
        );
    }

    #[test]
    fn a_tiny_wheel_does_not_panic() {
        assert_eq!(wheel(0).width(), 1);
        assert_eq!(wheel(1).width(), 1);
    }
}
