//! Colours: RGBA, HSV, the colour wheel and the recent-colours strip.

/// A straight (non-premultiplied) RGBA8 colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    /// Red, 0..=255.
    pub r: u8,
    /// Green, 0..=255.
    pub g: u8,
    /// Blue, 0..=255.
    pub b: u8,
    /// Alpha, 0 (clear) ..= 255 (opaque).
    pub a: u8,
}

impl Rgba {
    /// Opaque colour from three channels.
    const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Rgba { r, g, b, a: 255 }
    }

    /// Parses `#rrggbb` (case-insensitive) into an opaque colour. Anything
    /// else, including a missing `#` or a short form, gives `None`.
    pub fn from_hex(s: &str) -> Option<Rgba> {
        let digits = s.strip_prefix('#')?;
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let channel = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
        Some(Rgba::rgb(channel(0)?, channel(2)?, channel(4)?))
    }

    /// Opaque colour from hue (degrees, any value), saturation and
    /// lightness (both 0..=1, clamped).
    pub fn from_hsl(h: f32, s: f32, l: f32) -> Rgba {
        let s = s.clamp(0.0, 1.0);
        let l = l.clamp(0.0, 1.0);
        let h = h.rem_euclid(360.0) / 60.0;
        let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let m = l - c / 2.0;
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let byte = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgba::rgb(byte(r), byte(g), byte(b))
    }

    /// The colour as lower-case `#rrggbb`; alpha is not part of it.
    pub fn to_hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

/// A colour as hue, saturation and value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hsv {
    /// Hue in degrees, 0..360 (0 is red).
    pub h: f32,
    /// Saturation, 0..=1.
    pub s: f32,
    /// Value (brightness), 0..=1.
    pub v: f32,
}

impl Hsv {
    /// Converts a colour to HSV; alpha is dropped.
    pub fn from_rgba(c: Rgba) -> Hsv {
        let r = c.r as f32 / 255.0;
        let g = c.g as f32 / 255.0;
        let b = c.b as f32 / 255.0;
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let h = if delta == 0.0 {
            0.0
        } else if max == r {
            60.0 * ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        let s = if max == 0.0 { 0.0 } else { delta / max };
        Hsv { h, s, v: max }
    }

    /// Converts back to RGBA with the given alpha.
    pub fn to_rgba(self, alpha: u8) -> Rgba {
        let h = self.h.rem_euclid(360.0) / 60.0;
        let s = self.s.clamp(0.0, 1.0);
        let v = self.v.clamp(0.0, 1.0);
        let c = v * s;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let m = v - c;
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let byte = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Rgba {
            r: byte(r),
            g: byte(g),
            b: byte(b),
            a: alpha,
        }
    }
}

/// The colour under a point of the wheel, given as an offset from its
/// centre. Hue is 0 degrees at the top and grows clockwise; saturation is
/// the distance over `radius`, capped at 1; `v` is the wheel's brightness.
pub fn wheel_pick(dx: f32, dy: f32, radius: f32, v: f32) -> Hsv {
    let h = dx.atan2(-dy).to_degrees().rem_euclid(360.0);
    let s = if radius > 0.0 {
        (dx.hypot(dy) / radius).min(1.0)
    } else {
        0.0
    };
    Hsv { h, s, v }
}

/// Where a colour sits on the wheel: the offset from the centre, the
/// inverse of [`wheel_pick`].
pub fn wheel_point(hsv: Hsv, radius: f32) -> (f32, f32) {
    let angle = hsv.h.to_radians();
    let dist = hsv.s.clamp(0.0, 1.0) * radius;
    (dist * angle.sin(), -dist * angle.cos())
}

/// The four most recently used colours, newest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recent(pub [Rgba; 4]);

impl Default for Recent {
    /// Orange, red, yellow and blue.
    fn default() -> Self {
        Recent([
            Rgba::rgb(0xff, 0x6a, 0x1a),
            Rgba::rgb(0xe5, 0x48, 0x4d),
            Rgba::rgb(0xf5, 0xc4, 0x00),
            Rgba::rgb(0x0a, 0x84, 0xff),
        ])
    }
}

impl Recent {
    /// Puts `c` first. A colour already in the strip moves up instead of
    /// appearing twice; otherwise the oldest one drops off.
    pub fn push(&mut self, c: Rgba) {
        let end = self.0.iter().position(|x| *x == c).unwrap_or(3);
        self.0.copy_within(0..end, 1);
        self.0[0] = c;
    }
}

/// A readable text colour on top of `c`: near-black on light colours,
/// white on dark ones.
pub fn text_on(c: Rgba) -> Rgba {
    let luma = 0.299 * c.r as f32 + 0.587 * c.g as f32 + 0.114 * c.b as f32;
    if luma > 0.62 * 255.0 {
        Rgba::rgb(0x1d, 0x1d, 0x1f)
    } else {
        Rgba::rgb(0xff, 0xff, 0xff)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Rgba {
        Rgba::from_hex(s).unwrap()
    }

    #[test]
    fn hex_round_trip() {
        assert_eq!(hex("#FF6A1A").to_hex(), "#ff6a1a");
        assert_eq!(
            hex("#FF6A1A"),
            Rgba {
                r: 255,
                g: 106,
                b: 26,
                a: 255
            }
        );
        assert_eq!(Rgba::from_hex("ff6a1a"), None);
        assert_eq!(Rgba::from_hex("#ff6a1"), None);
        assert_eq!(Rgba::from_hex("#ff6a1ab"), None);
        assert_eq!(Rgba::from_hex("#gg6a1a"), None);
    }

    #[test]
    fn hsl_primaries_and_greys() {
        assert_eq!(Rgba::from_hsl(0.0, 1.0, 0.5), hex("#ff0000"));
        assert_eq!(Rgba::from_hsl(120.0, 1.0, 0.5), hex("#00ff00"));
        assert_eq!(Rgba::from_hsl(240.0, 1.0, 0.5), hex("#0000ff"));
        assert_eq!(Rgba::from_hsl(480.0, 1.0, 0.5), hex("#00ff00"));
        assert_eq!(Rgba::from_hsl(77.0, 0.0, 1.0), hex("#ffffff"));
        assert_eq!(Rgba::from_hsl(77.0, 0.9, 0.0), hex("#000000"));
        // Light orange: hsl(30, 100%, 75%).
        assert_eq!(Rgba::from_hsl(30.0, 1.0, 0.75), hex("#ffbf80"));
    }

    #[test]
    fn hsv_round_trip() {
        for h in ["#ff6a1a", "#30a46c", "#ffffff", "#000000"] {
            let c = hex(h);
            let back = Hsv::from_rgba(c).to_rgba(255);
            assert!((c.r as i16 - back.r as i16).abs() <= 1, "{h} r");
            assert!((c.g as i16 - back.g as i16).abs() <= 1, "{h} g");
            assert!((c.b as i16 - back.b as i16).abs() <= 1, "{h} b");
            assert_eq!(back.a, 255);
        }
    }

    #[test]
    fn wheel_pick_top_is_red() {
        let c = wheel_pick(0.0, -100.0, 100.0, 1.0);
        assert!(c.h < 0.5 || c.h > 359.5, "h = {}", c.h);
        assert!((c.s - 1.0).abs() < 1e-6);
    }

    #[test]
    fn wheel_pick_right_is_90() {
        let c = wheel_pick(100.0, 0.0, 100.0, 1.0);
        assert!((c.h - 90.0).abs() < 0.5, "h = {}", c.h);
    }

    #[test]
    fn wheel_pick_clamps_outside() {
        let c = wheel_pick(300.0, 0.0, 100.0, 1.0);
        assert!((c.s - 1.0).abs() < 1e-6);
    }

    #[test]
    fn wheel_point_inverts_pick() {
        for (dx, dy) in [(0.0, -60.0), (40.0, 30.0), (-70.0, 10.0), (20.0, 80.0)] {
            let (x, y) = wheel_point(wheel_pick(dx, dy, 100.0, 1.0), 100.0);
            assert!(
                (x - dx).abs() < 0.5 && (y - dy).abs() < 0.5,
                "{dx},{dy} -> {x},{y}"
            );
        }
    }

    #[test]
    fn recent_push_moves_to_front() {
        let mut r = Recent::default();
        assert_eq!(
            r.0,
            [
                hex("#ff6a1a"),
                hex("#e5484d"),
                hex("#f5c400"),
                hex("#0a84ff")
            ]
        );
        r.push(hex("#30a46c"));
        assert_eq!(
            r.0,
            [
                hex("#30a46c"),
                hex("#ff6a1a"),
                hex("#e5484d"),
                hex("#f5c400")
            ]
        );
        r.push(hex("#e5484d"));
        assert_eq!(
            r.0,
            [
                hex("#e5484d"),
                hex("#30a46c"),
                hex("#ff6a1a"),
                hex("#f5c400")
            ]
        );
    }

    #[test]
    fn text_on_yellow_is_dark() {
        assert_eq!(text_on(hex("#f5c400")), hex("#1d1d1f"));
        assert_eq!(text_on(hex("#0a84ff")), hex("#ffffff"));
    }
}
