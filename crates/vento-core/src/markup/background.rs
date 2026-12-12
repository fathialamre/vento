//! Backgrounds behind the picture: the presets, the seeded random mesh and
//! the layout of the picture inside its frame. This is data and geometry
//! only; the renderer paints a [`Fill`].

use super::MAX_PIXELS;
use super::color::Rgba;
use super::units::unit_px;

/// What fills the frame behind the picture.
#[derive(Debug, Clone, PartialEq)]
pub enum Fill {
    /// A linear gradient from the top-left corner to the bottom-right
    /// (135 degrees). Stops are positions 0..=1 and colours, in order.
    Linear {
        /// Gradient stops, first at 0 and last at 1.
        stops: Vec<(f32, Rgba)>,
    },
    /// Three radial blobs over a flat base colour.
    Mesh {
        /// The colour under the blobs.
        base: Rgba,
        /// Each blob: x and y as fractions of the frame (0..=1), its
        /// colour, and the fraction of the frame at which it has faded to
        /// transparent.
        blobs: [(f32, f32, Rgba, f32); 3],
    },
}

/// A background look. `Random` is made from the seed; the others ignore it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    /// A soft mesh from the background's seed.
    Random,
    /// Orange to coral.
    Sunset,
    /// Violet through blue to aqua.
    Sky,
    /// Green to deep blue.
    Ocean,
    /// Yellow to peach.
    Peach,
    /// Pink, blue and green blobs over off-white.
    Pastel,
    /// Dark grey.
    Graphite,
    /// Vento orange.
    Vento,
}

impl Preset {
    /// Every preset, in the order the panel lists them.
    pub const ALL: [Preset; 8] = [
        Preset::Random,
        Preset::Sunset,
        Preset::Sky,
        Preset::Ocean,
        Preset::Peach,
        Preset::Pastel,
        Preset::Graphite,
        Preset::Vento,
    ];

    /// The settings key: lower-case name.
    pub fn key(&self) -> &'static str {
        match self {
            Preset::Random => "random",
            Preset::Sunset => "sunset",
            Preset::Sky => "sky",
            Preset::Ocean => "ocean",
            Preset::Peach => "peach",
            Preset::Pastel => "pastel",
            Preset::Graphite => "graphite",
            Preset::Vento => "vento",
        }
    }

    /// The preset for a settings key, or `None` for an unknown one.
    pub fn from_key(key: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| p.key() == key)
    }

    /// What this preset paints. `seed` matters only for `Random`.
    pub fn fill(&self, seed: u64) -> Fill {
        let two = |a: &str, b: &str| Fill::Linear {
            stops: vec![(0.0, hex(a)), (1.0, hex(b))],
        };
        match self {
            Preset::Random => mesh_from_seed(seed),
            Preset::Sunset => two("#ff9a5a", "#ff5e62"),
            Preset::Sky => Fill::Linear {
                stops: vec![
                    (0.0, hex("#7f7fd5")),
                    (0.5, hex("#86a8e7")),
                    (1.0, hex("#91eae4")),
                ],
            },
            Preset::Ocean => two("#43cea2", "#185a9d"),
            Preset::Peach => two("#f6d365", "#fda085"),
            Preset::Pastel => Fill::Mesh {
                base: hex("#fdfbfb"),
                blobs: [
                    (0.2, 0.2, hex("#ffd1dc"), 0.50),
                    (0.8, 0.3, hex("#c1e1ff"), 0.55),
                    (0.5, 0.9, hex("#d4f7d4"), 0.55),
                ],
            },
            Preset::Graphite => two("#2b2b2f", "#4a4a52"),
            Preset::Vento => two("#ff6a1a", "#ffb347"),
        }
    }
}

/// A colour from literal `#rrggbb` text in this file.
fn hex(s: &str) -> Rgba {
    Rgba::from_hex(s).expect("preset colours are valid hex")
}

/// The generator the canvas used: mulberry32, seeded with the low 32 bits.
struct Mulberry32(u32);

impl Mulberry32 {
    /// A generator for `seed`; only its low 32 bits count.
    fn new(seed: u64) -> Self {
        Mulberry32(seed as u32)
    }

    /// The next number, 0 <= n < 1.
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6D2B79F5);
        let a = self.0;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        (t ^ (t >> 14)) as f64 / 4_294_967_296.0
    }
}

/// The random background for a seed: three radial blobs over a tint, the
/// same look the canvas made. The same seed always gives the same fill.
pub fn mesh_from_seed(seed: u64) -> Fill {
    let mut rng = Mulberry32::new(seed);
    let h = (rng.next() * 360.0).floor() as u32;
    let h2 = (h + 40 + (rng.next() * 80.0).floor() as u32) % 360;
    let h3 = (h + 150 + (rng.next() * 60.0).floor() as u32) % 360;
    let mut at = || (rng.next() as f32, rng.next() as f32);
    let (x1, y1) = at();
    let (x2, y2) = at();
    let (x3, y3) = at();
    Fill::Mesh {
        base: Rgba::from_hsl(h as f32, 0.70, 0.86),
        blobs: [
            (x1, y1, Rgba::from_hsl(h as f32, 0.90, 0.62), 0.55),
            (x2, y2, Rgba::from_hsl(h2 as f32, 0.85, 0.60), 0.55),
            (x3, y3, Rgba::from_hsl(h3 as f32, 0.80, 0.68), 0.60),
        ],
    }
}

/// The shadow under the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shadow {
    /// No shadow.
    None,
    /// A light, close shadow.
    Soft,
    /// A strong, far shadow.
    Deep,
}

impl Shadow {
    /// The settings key: `none`, `soft` or `deep`.
    pub fn key(&self) -> &'static str {
        match self {
            Shadow::None => "none",
            Shadow::Soft => "soft",
            Shadow::Deep => "deep",
        }
    }

    /// The shadow for a settings key, or `None` for an unknown one.
    pub fn from_key(key: &str) -> Option<Shadow> {
        [Shadow::None, Shadow::Soft, Shadow::Deep]
            .into_iter()
            .find(|s| s.key() == key)
    }
}

/// The shape of the frame behind the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aspect {
    /// The picture plus padding all round.
    Auto,
    /// 16:9.
    Wide,
    /// 1:1.
    Square,
    /// 4:3.
    Classic,
}

impl Aspect {
    /// The settings key: `auto`, `16:9`, `1:1` or `4:3`.
    pub fn key(&self) -> &'static str {
        match self {
            Aspect::Auto => "auto",
            Aspect::Wide => "16:9",
            Aspect::Square => "1:1",
            Aspect::Classic => "4:3",
        }
    }

    /// The aspect for a settings key, or `None` for an unknown one.
    pub fn from_key(key: &str) -> Option<Aspect> {
        [Aspect::Auto, Aspect::Wide, Aspect::Square, Aspect::Classic]
            .into_iter()
            .find(|a| a.key() == key)
    }

    /// Width and height of the ratio, or `None` for `Auto`.
    fn ratio(&self) -> Option<(u64, u64)> {
        match self {
            Aspect::Auto => None,
            Aspect::Wide => Some((16, 9)),
            Aspect::Square => Some((1, 1)),
            Aspect::Classic => Some((4, 3)),
        }
    }
}

/// The background behind the picture and how it is laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Background {
    /// Which look.
    pub preset: Preset,
    /// The seed for the `Random` preset.
    pub seed: u64,
    /// Space round the picture in reference units, 16..=120.
    pub padding: u8,
    /// Corner radius of the picture in reference units, 0..=32.
    pub corners: u8,
    /// The shadow under the picture.
    pub shadow: Shadow,
    /// The shape of the frame.
    pub aspect: Aspect,
}

impl Default for Background {
    /// Random, seed 0, padding 56, corners 12, soft shadow, auto size.
    fn default() -> Self {
        Background {
            preset: Preset::Random,
            seed: 0,
            padding: 56,
            corners: 12,
            shadow: Shadow::Soft,
            aspect: Aspect::Auto,
        }
    }
}

impl Background {
    /// Smallest and largest padding, in reference units.
    pub const PADDING: std::ops::RangeInclusive<u8> = 16..=120;
    /// Smallest and largest corner radius, in reference units.
    pub const CORNERS: std::ops::RangeInclusive<u8> = 0..=32;

    /// The same background with padding and corners held to their ranges.
    pub fn clamped(self) -> Background {
        Background {
            padding: self
                .padding
                .clamp(*Self::PADDING.start(), *Self::PADDING.end()),
            corners: self
                .corners
                .clamp(*Self::CORNERS.start(), *Self::CORNERS.end()),
            ..self
        }
    }

    /// What this background paints behind the picture.
    pub fn fill(&self) -> Fill {
        self.preset.fill(self.seed)
    }
}

/// Where the picture sits in the saved frame, in whole pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// Frame width.
    pub width: u32,
    /// Frame height.
    pub height: u32,
    /// Picture's left edge in the frame.
    pub pic_x: u32,
    /// Picture's top edge in the frame.
    pub pic_y: u32,
}

/// The frame for a `pic_w` by `pic_h` picture, with the reference unit
/// taken from that picture's own long side. See [`layout_with_unit`].
pub fn layout(pic_w: u32, pic_h: u32, bg: Option<&Background>) -> Frame {
    layout_with_unit(pic_w, pic_h, bg, unit_px(pic_w.max(pic_h)))
}

/// The largest frame, in pixels, that layout makes when it can help it.
pub const MAX_FRAME_PIXELS: u64 = 2 * MAX_PIXELS;

/// The frame for a `pic_w` by `pic_h` picture when one reference unit is
/// `unit` pixels (the renderer passes the unit of the uncropped picture, so
/// a crop does not change the padding's weight). Without a background the
/// frame is the picture. With one, padding is `padding` units. `Auto` adds
/// it on every side; a fixed aspect takes the smallest frame of that ratio
/// with at least the padding on every side. No frame is larger than
/// [`MAX_FRAME_PIXELS`] if that can be helped: a fixed aspect over it falls
/// back to `Auto`, and an `Auto` frame over it gets the largest whole-pixel
/// padding that fits, down to none (only a picture already over the limit
/// gives a larger frame). The picture is centred, rounding down.
pub fn layout_with_unit(pic_w: u32, pic_h: u32, bg: Option<&Background>, unit: f32) -> Frame {
    let Some(bg) = bg else {
        return Frame {
            width: pic_w,
            height: pic_h,
            pic_x: 0,
            pic_y: 0,
        };
    };
    let (w, h) = (pic_w as u64, pic_h as u64);
    let pad = (bg.padding as f32 * unit).round() as u64;
    let fixed = bg.aspect.ratio().and_then(|(rw, rh)| {
        // Whole-number arithmetic keeps exact ratios exact.
        let need_w = w + 2 * pad;
        let need_h = h + 2 * pad;
        let width = need_w.max((need_h * rw).div_ceil(rh));
        let height = (width * rh + rw / 2) / rw;
        (width.saturating_mul(height) <= MAX_FRAME_PIXELS).then_some((width, height))
    });
    let (width, height) = fixed.unwrap_or_else(|| {
        let pad = auto_padding(w, h, pad);
        (w + 2 * pad, h + 2 * pad)
    });
    Frame {
        width: width as u32,
        height: height as u32,
        pic_x: ((width - w) / 2) as u32,
        pic_y: ((height - h) / 2) as u32,
    }
}

/// The largest padding up to `pad` for which a `w` by `h` picture with that
/// padding on every side stays within [`MAX_FRAME_PIXELS`]; 0 when even
/// the bare picture does not.
fn auto_padding(w: u64, h: u64, pad: u64) -> u64 {
    let fits = |p: u64| (w + 2 * p).saturating_mul(h + 2 * p) <= MAX_FRAME_PIXELS;
    if fits(pad) {
        return pad;
    }
    if !fits(0) {
        return 0;
    }
    // Root of (w + 2p)(h + 2p) = limit, then nudged onto whole pixels.
    let (sum, prod, limit) = (
        w as f64 + h as f64,
        w as f64 * h as f64,
        MAX_FRAME_PIXELS as f64,
    );
    let root = (-sum + (sum * sum - 4.0 * (prod - limit)).sqrt()) / 4.0;
    let mut p = (root.max(0.0) as u64).min(pad);
    while p > 0 && !fits(p) {
        p -= 1;
    }
    while p < pad && fits(p + 1) {
        p += 1;
    }
    p
}

#[cfg(test)]
mod tests {
    use super::super::color::{Hsv, Rgba};
    use super::*;

    fn hex(s: &str) -> Rgba {
        Rgba::from_hex(s).unwrap()
    }

    fn mesh_hues(fill: &Fill) -> [f32; 3] {
        let Fill::Mesh { blobs, .. } = fill else {
            panic!("not a mesh");
        };
        [0, 1, 2].map(|i| Hsv::from_rgba(blobs[i].2).h)
    }

    /// Hue difference `a - b` in degrees, 0..360.
    fn diff(a: f32, b: f32) -> f32 {
        (a - b).rem_euclid(360.0)
    }

    #[test]
    fn mulberry32_matches_the_canvas() {
        // Values from the canvas's JavaScript mulberry32.
        let mut r = Mulberry32::new(1);
        assert!((r.next() - 0.6270739405881613).abs() < 1e-12);
        assert!((r.next() - 0.002735721180215478).abs() < 1e-12);
        assert!((r.next() - 0.5274470399599522).abs() < 1e-12);
        let mut r = Mulberry32::new(7);
        assert!((r.next() - 0.011704753153026104).abs() < 1e-12);
        // Only the low 32 bits of the seed count.
        let mut a = Mulberry32::new(7 + (1 << 32));
        let mut b = Mulberry32::new(7);
        assert_eq!(a.next(), b.next());
    }

    #[test]
    fn mesh_is_deterministic() {
        assert_eq!(mesh_from_seed(5), mesh_from_seed(5));
        assert_ne!(mesh_from_seed(1), mesh_from_seed(2));
    }

    #[test]
    fn mesh_hues_follow_spec() {
        for seed in [7, 1, 99, 123456] {
            let [h, h2, h3] = mesh_hues(&mesh_from_seed(seed));
            // Colours are rounded to bytes, so allow a degree of slack.
            let d2 = diff(h2, h);
            let d3 = diff(h3, h);
            assert!((39.0..121.0).contains(&d2), "seed {seed}: h2-h = {d2}");
            assert!((149.0..211.0).contains(&d3), "seed {seed}: h3-h = {d3}");
        }
    }

    #[test]
    fn mesh_follows_the_draw_order() {
        // Seed 7: draws 0.0117 -> h 4, 0.0620 -> h2 48, 0.9769 -> h3 212.
        let [h, h2, h3] = mesh_hues(&mesh_from_seed(7));
        assert!((h - 4.0).abs() < 1.5, "h = {h}");
        assert!((h2 - 48.0).abs() < 1.5, "h2 = {h2}");
        assert!((h3 - 212.0).abs() < 1.5, "h3 = {h3}");
        let Fill::Mesh { blobs, .. } = mesh_from_seed(7) else {
            panic!("not a mesh");
        };
        assert_eq!([blobs[0].3, blobs[1].3, blobs[2].3], [0.55, 0.55, 0.60]);
        assert!(blobs.iter().all(|b| (0.0..=1.0).contains(&b.0)));
        assert!(blobs.iter().all(|b| (0.0..=1.0).contains(&b.1)));
    }

    #[test]
    fn presets_keys_round_trip() {
        assert_eq!(Preset::ALL.len(), 8);
        for p in Preset::ALL {
            assert_eq!(Preset::from_key(p.key()), Some(p));
        }
        assert_eq!(Preset::Random.key(), "random");
        assert_eq!(Preset::Sunset.key(), "sunset");
        assert_eq!(Preset::from_key("nope"), None);
        for s in [Shadow::None, Shadow::Soft, Shadow::Deep] {
            assert_eq!(Shadow::from_key(s.key()), Some(s));
        }
        for a in [Aspect::Auto, Aspect::Wide, Aspect::Square, Aspect::Classic] {
            assert_eq!(Aspect::from_key(a.key()), Some(a));
        }
        assert_eq!(Aspect::Wide.key(), "16:9");
        assert_eq!(Shadow::from_key("heavy"), None);
    }

    #[test]
    fn sunset_stops() {
        let Fill::Linear { stops } = Preset::Sunset.fill(0) else {
            panic!("not linear");
        };
        assert_eq!(stops, vec![(0.0, hex("#ff9a5a")), (1.0, hex("#ff5e62"))]);
    }

    #[test]
    fn sky_has_a_middle_stop() {
        let Fill::Linear { stops } = Preset::Sky.fill(0) else {
            panic!("not linear");
        };
        assert_eq!(
            stops,
            vec![
                (0.0, hex("#7f7fd5")),
                (0.5, hex("#86a8e7")),
                (1.0, hex("#91eae4"))
            ]
        );
    }

    #[test]
    fn pastel_is_blobs_over_a_tint() {
        let Fill::Mesh { base, blobs } = Preset::Pastel.fill(0) else {
            panic!("not a mesh");
        };
        assert_eq!(base, hex("#fdfbfb"));
        assert_eq!(
            (blobs[0].0, blobs[0].1, blobs[0].2),
            (0.2, 0.2, hex("#ffd1dc"))
        );
        assert_eq!(
            (blobs[1].0, blobs[1].1, blobs[1].2),
            (0.8, 0.3, hex("#c1e1ff"))
        );
        assert_eq!(
            (blobs[2].0, blobs[2].1, blobs[2].2),
            (0.5, 0.9, hex("#d4f7d4"))
        );
        assert!(blobs.iter().all(|b| (0.5..=0.55).contains(&b.3)));
    }

    #[test]
    fn random_preset_uses_the_seed() {
        assert_eq!(Preset::Random.fill(9), mesh_from_seed(9));
        assert_ne!(Preset::Random.fill(9), Preset::Random.fill(10));
    }

    #[test]
    fn default_background() {
        assert_eq!(
            Background::default(),
            Background {
                preset: Preset::Random,
                seed: 0,
                padding: 56,
                corners: 12,
                shadow: Shadow::Soft,
                aspect: Aspect::Auto,
            }
        );
    }

    #[test]
    fn layout_without_background() {
        assert_eq!(
            layout(1000, 600, None),
            Frame {
                width: 1000,
                height: 600,
                pic_x: 0,
                pic_y: 0
            }
        );
    }

    #[test]
    fn layout_auto_padding() {
        let bg = Background::default();
        assert_eq!(
            layout(1000, 600, Some(&bg)),
            Frame {
                width: 1112,
                height: 712,
                pic_x: 56,
                pic_y: 56
            }
        );
    }

    #[test]
    fn layout_auto_padding_scales_with_the_picture() {
        let bg = Background::default();
        // 56 units of a 3000 px picture are 168 px.
        let f = layout(3000, 2000, Some(&bg));
        assert_eq!(
            (f.width, f.height, f.pic_x, f.pic_y),
            (3336, 2336, 168, 168)
        );
    }

    #[test]
    fn layout_square_holds_picture() {
        let bg = Background {
            aspect: Aspect::Square,
            ..Background::default()
        };
        assert_eq!(
            layout(1000, 600, Some(&bg)),
            Frame {
                width: 1112,
                height: 1112,
                pic_x: 56,
                pic_y: 256
            }
        );
    }

    #[test]
    fn layout_wide_scales_padding() {
        let bg = Background {
            aspect: Aspect::Wide,
            padding: 50,
            ..Background::default()
        };
        // 50 units of a 2000 px picture are 100 px.
        let f = layout(2000, 1000, Some(&bg));
        assert!(f.width >= 2200, "width {}", f.width);
        assert_eq!(f.height, (f.width as f64 * 9.0 / 16.0).round() as u32);
        assert!(f.pic_x >= 100 && f.width - f.pic_x - 2000 >= 100);
        assert!(f.pic_y >= 100 && f.height - f.pic_y - 1000 >= 100);
    }

    #[test]
    fn layout_tall_picture_widens_the_frame() {
        let bg = Background {
            aspect: Aspect::Classic,
            ..Background::default()
        };
        // 400x1000: pad 56, so the height needs 1112 and the 4:3 width 1483.
        let f = layout(400, 1000, Some(&bg));
        assert_eq!((f.width, f.height), (1483, 1112));
        assert_eq!(f.pic_x, (1483 - 400) / 2);
        assert_eq!(f.pic_y, 56);
    }

    #[test]
    fn huge_fixed_aspect_falls_back_to_auto() {
        let square = Background {
            aspect: Aspect::Square,
            ..Background::default()
        };
        let auto = Background::default();
        // A square frame round a 40000x1000 strip would be about 2 billion
        // pixels.
        assert_eq!(
            layout(40000, 1000, Some(&square)),
            layout(40000, 1000, Some(&auto))
        );
        // An ordinary picture still gets its square.
        let f = layout(1000, 600, Some(&square));
        assert_eq!(f.width, f.height);
    }

    #[test]
    fn auto_frame_is_capped() {
        let bg = Background {
            padding: 120,
            ..Background::default()
        };
        // 120 units of 40 px would make a 49600x10600 frame (526 MP).
        let f = layout(40000, 1000, Some(&bg));
        assert!(
            f.width as u64 * f.height as u64 <= 2 * MAX_PIXELS,
            "{}x{}",
            f.width,
            f.height
        );
        assert!(f.pic_x + 40000 <= f.width && f.pic_y + 1000 <= f.height);
        // The padding shrank as little as it could: one more pixel on each
        // side would go over.
        let pad = f.pic_x as u64;
        assert_eq!(f.pic_y as u64, pad);
        assert!((40000 + 2 * (pad + 1)) * (1000 + 2 * (pad + 1)) > 2 * MAX_PIXELS);
    }

    #[test]
    fn scrolling_screenshot_is_capped() {
        let f = layout(1290, 30000, Some(&Background::default()));
        assert!(
            f.width as u64 * f.height as u64 <= 2 * MAX_PIXELS,
            "{}x{}",
            f.width,
            f.height
        );
        assert!(f.pic_x + 1290 <= f.width && f.pic_y + 30000 <= f.height);
        assert!(f.pic_x > 0, "some padding is left");
    }

    #[test]
    fn layout_with_unit_uses_the_given_unit() {
        let bg = Background::default();
        // A 400x300 crop of a 2000 px picture: 56 units of 2 px each.
        let f = layout_with_unit(400, 300, Some(&bg), 2.0);
        assert_eq!((f.width, f.height, f.pic_x, f.pic_y), (624, 524, 112, 112));
        assert_eq!(
            layout_with_unit(1000, 600, Some(&bg), unit_px(1000)),
            layout(1000, 600, Some(&bg))
        );
    }

    #[test]
    fn layout_frame_always_holds_the_picture_with_padding() {
        for aspect in [Aspect::Auto, Aspect::Wide, Aspect::Square, Aspect::Classic] {
            for (w, h) in [(1000, 600), (333, 777), (1920, 1080), (50, 50), (4000, 90)] {
                for padding in [16, 56, 120] {
                    let bg = Background {
                        padding,
                        aspect,
                        ..Background::default()
                    };
                    let pad = (padding as f32 * unit_px(w.max(h))).round() as u32;
                    let f = layout(w, h, Some(&bg));
                    assert!(
                        f.pic_x >= pad && f.width - f.pic_x - w >= pad,
                        "{aspect:?} {w}x{h} x"
                    );
                    assert!(
                        f.pic_y >= pad && f.height - f.pic_y - h >= pad,
                        "{aspect:?} {w}x{h} y"
                    );
                }
            }
        }
    }
}
