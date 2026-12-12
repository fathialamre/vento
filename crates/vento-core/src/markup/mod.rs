//! Markup: drawing on a picture. This module holds the platform-free
//! pieces: the picture type, the reference units, the colour helpers, the
//! shapes, the document with its undo history, the backgrounds and the
//! renderer that turns them into pixels, and the window's tools.

pub mod background;
pub mod brush;
pub mod color;
pub mod doc;
pub mod mosaic;
pub mod render;
pub mod save;
pub mod shape;
pub mod text;
pub mod tool;
pub mod units;

/// Largest picture Markup opens, in pixels (width times height).
pub const MAX_PIXELS: u64 = 40_000_000;

/// A decoded picture: straight RGBA8, rows top-down.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// `width * height * 4` bytes, straight (non-premultiplied) alpha.
    pub rgba: Vec<u8>,
}

impl Picture {
    /// The longer of the two sides in pixels; reference units scale by it.
    pub fn long_side(&self) -> u32 {
        self.width.max(self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_side_is_the_larger_side() {
        let p = Picture {
            width: 300,
            height: 200,
            rgba: Vec::new(),
        };
        assert_eq!(p.long_side(), 300);
        let p = Picture {
            width: 200,
            height: 300,
            rgba: Vec::new(),
        };
        assert_eq!(p.long_side(), 300);
    }

    #[test]
    fn max_pixels_is_forty_million() {
        assert_eq!(MAX_PIXELS, 40_000_000);
    }
}
