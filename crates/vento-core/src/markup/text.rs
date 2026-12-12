//! Text on pictures: lines split on line breaks, each line put in display order
//! with the Unicode bidi algorithm, every run shaped with harfrust (so
//! Arabic joins and ligates), and glyph outlines from skrifa as tiny-skia
//! paths. Lengths are picture pixels.

use std::fmt;

use harfrust::{Direction, ShapeOptions, ShaperData, UnicodeBuffer};
use skrifa::instance::{LocationRef, Size};
use skrifa::metrics::Metrics;
use skrifa::outline::{DrawSettings, OutlineGlyphCollection, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use tiny_skia::{Path, PathBuilder};
use unicode_bidi::BidiInfo;

/// Text size of a label, in reference units.
pub const LABEL_SIZE: f32 = 18.0;
/// Space above and below a label's text, in reference units.
pub const LABEL_PAD_Y: f32 = 6.0;
/// Space left and right of a label's text, in reference units.
pub const LABEL_PAD_X: f32 = 10.0;
/// Corner radius of a label, in reference units.
pub const LABEL_RADIUS: f32 = 6.0;
/// Text size of a step badge's number, in reference units.
pub const STEP_NUMBER_SIZE: f32 = 13.0;

/// A loaded font for text labels and step numbers. Without one the renderer
/// leaves Text and Step shapes out.
pub struct TextFont {
    /// The font file.
    font: FontRef<'static>,
    /// Shaping tables read once from the font.
    shaper: ShaperData,
    /// Glyph outlines.
    outlines: OutlineGlyphCollection<'static>,
    /// Line metrics in font units.
    metrics: Metrics,
}

impl fmt::Debug for TextFont {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TextFont")
            .field("units_per_em", &self.metrics.units_per_em)
            .finish_non_exhaustive()
    }
}

/// Laid-out text: its size and where each glyph goes.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayout {
    /// Width of the widest line.
    pub width: f32,
    /// Height of all the lines.
    pub height: f32,
    /// Every glyph, line by line, each line left to right as displayed.
    pub glyphs: Vec<PlacedGlyph>,
}

/// One glyph of a [`TextLayout`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedGlyph {
    /// Glyph id in the font.
    pub id: u32,
    /// Where the glyph's origin goes, from the layout's left edge.
    pub x: f32,
    /// Where the glyph's origin goes, from the layout's top edge: its
    /// line's baseline, moved by any mark offset.
    pub y: f32,
}

/// One shaped glyph, in font units.
#[derive(Debug, Clone, Copy)]
struct Shaped {
    /// Glyph id in the font.
    id: u32,
    /// How far the pen moves after it.
    advance: i32,
    /// Shift right from the pen.
    dx: i32,
    /// Shift up from the baseline.
    dy: i32,
}

/// One laid-out line, in font units.
struct Line {
    /// Glyph id, x from the line's left edge, shift up from the baseline.
    glyphs: Vec<(u32, f32, f32)>,
    /// Total advance.
    width: f32,
    /// Whether the line's paragraph direction is right to left.
    rtl: bool,
}

impl TextFont {
    /// The font in `bytes` (a TrueType or OpenType file), or `None` when it
    /// cannot be read.
    pub fn new(bytes: &'static [u8]) -> Option<TextFont> {
        let font = FontRef::new(bytes).ok()?;
        let metrics = font.metrics(Size::unscaled(), LocationRef::default());
        if metrics.units_per_em == 0 {
            return None;
        }
        Some(TextFont {
            shaper: ShaperData::new(&font),
            outlines: font.outline_glyphs(),
            metrics,
            font,
        })
    }

    /// Lays out `text` at `size_px`: one line per line break (`\n`, `\r\n`,
    /// `\r`, U+0085, U+2028 or U+2029; a tab counts as a space), each in display
    /// order with its own paragraph direction (from its first strong
    /// character) and aligned to that direction's start, right-to-left
    /// lines to the right edge.
    pub fn layout(&self, text: &str, size_px: f32) -> TextLayout {
        let m = &self.metrics;
        let scale = size_px / f32::from(m.units_per_em);
        let line_height = (m.ascent - m.descent + m.leading) * scale;
        let text = normalise_breaks(text);
        let lines: Vec<Line> = text.split('\n').map(|l| self.line(l)).collect();
        let width = lines.iter().map(|l| l.width).fold(0.0, f32::max) * scale;
        let mut glyphs = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            let start = if line.rtl {
                width - line.width * scale
            } else {
                0.0
            };
            let baseline = i as f32 * line_height + m.ascent * scale;
            glyphs.extend(line.glyphs.iter().map(|&(id, x, up)| PlacedGlyph {
                id,
                x: start + x * scale,
                y: baseline - up * scale,
            }));
        }
        TextLayout {
            width,
            height: lines.len() as f32 * line_height,
            glyphs,
        }
    }

    /// Lays out one line: its bidi runs in display order, each shaped in
    /// its own direction, side by side.
    fn line(&self, text: &str) -> Line {
        let bidi = BidiInfo::new(text, None);
        let Some(para) = bidi.paragraphs.first() else {
            return Line {
                glyphs: Vec::new(),
                width: 0.0,
                rtl: false,
            };
        };
        let (levels, runs) = bidi.visual_runs(para, para.range.clone());
        let mut glyphs = Vec::new();
        let mut pen = 0.0;
        for run in runs {
            for g in self.shape(&text[run.clone()], levels[run.start].is_rtl()) {
                glyphs.push((g.id, pen + g.dx as f32, g.dy as f32));
                pen += g.advance as f32;
            }
        }
        Line {
            glyphs,
            width: pen,
            rtl: para.level.is_rtl(),
        }
    }

    /// Shapes one run of `text`, right to left when `rtl`. Glyphs come in
    /// display order, left to right; lengths in font units.
    fn shape(&self, text: &str, rtl: bool) -> Vec<Shaped> {
        let mut buf = UnicodeBuffer::new();
        buf.push_str(text);
        buf.guess_segment_properties();
        buf.set_direction(if rtl {
            Direction::RightToLeft
        } else {
            Direction::LeftToRight
        });
        let shaper = self.shaper.shaper(&self.font).build();
        let out = shaper.shape(buf, ShapeOptions::new());
        out.glyph_infos()
            .iter()
            .zip(out.glyph_positions())
            .map(|(info, pos)| Shaped {
                id: info.glyph_id,
                advance: pos.x_advance,
                dx: pos.x_offset,
                dy: pos.y_offset,
            })
            .collect()
    }

    /// The outline of `glyph` at `size_px`, origin on the baseline, y down;
    /// `None` for glyphs with no ink (a space) or none in the font.
    pub fn outline(&self, glyph: u32, size_px: f32) -> Option<Path> {
        let outline = self.outlines.get(GlyphId::new(glyph))?;
        let mut pen = SkiaPen(PathBuilder::new());
        let settings = DrawSettings::unhinted(Size::new(size_px), LocationRef::default());
        outline.draw(settings, &mut pen).ok()?;
        pen.0.finish()
    }
}

/// Collects a skrifa outline (y up) as a tiny-skia path (y down).
struct SkiaPen(PathBuilder);

impl OutlinePen for SkiaPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, -y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, -y);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to(cx0, -cy0, x, -y);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.cubic_to(cx0, -cy0, cx1, -cy1, x, -y);
    }

    fn close(&mut self) {
        self.0.close();
    }
}

/// `text` with every line break as `\n` (`\r\n` counting as one) and every
/// tab as a space, so no break or tab reaches the shaper as a glyph.
fn normalise_breaks(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace(['\r', '\u{85}', '\u{2028}', '\u{2029}'], "\n")
        .replace('\t', " ")
}

/// Width and height of a text label holding `text`, padding included, when
/// one reference unit is `unit` picture pixels.
pub fn text_box(font: &TextFont, text: &str, unit: f32) -> (f32, f32) {
    let l = font.layout(text, LABEL_SIZE * unit);
    (
        l.width + 2.0 * LABEL_PAD_X * unit,
        l.height + 2.0 * LABEL_PAD_Y * unit,
    )
}

/// The app's bundled label font, for tests.
#[cfg(test)]
pub(crate) fn test_font() -> TextFont {
    TextFont::new(include_bytes!(
        "../../../vento/ui/fonts/IBMPlexSansArabic-SemiBold.ttf"
    ))
    .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn font() -> TextFont {
        test_font()
    }

    fn ids(l: &TextLayout) -> Vec<u32> {
        l.glyphs.iter().map(|g| g.id).collect()
    }

    /// The glyph harfrust gives the first character of `text` when it
    /// shapes the whole of it in its own direction.
    fn first_char_glyph(f: &TextFont, text: &str) -> u32 {
        let mut buf = UnicodeBuffer::new();
        buf.push_str(text);
        buf.guess_segment_properties();
        let out = f
            .shaper
            .shaper(&f.font)
            .build()
            .shape(buf, ShapeOptions::new());
        out.glyph_infos()
            .iter()
            .find(|g| g.cluster == 0)
            .unwrap()
            .glyph_id
    }

    #[test]
    fn latin_advances_left_to_right() {
        let l = font().layout("Abc", 40.0);
        assert_eq!(l.glyphs.len(), 3);
        assert!(l.glyphs.windows(2).all(|w| w[0].x < w[1].x), "{l:?}");
        assert!(l.width > 0.0 && l.height > 0.0);
    }

    #[test]
    fn arabic_is_shaped() {
        let f = font();
        let joined = ids(&f.layout("سلام", 40.0));
        let alone: Vec<u32> = "سلام"
            .chars()
            .map(|c| f.layout(&c.to_string(), 40.0).glyphs[0].id)
            .collect();
        let (mut a, mut b) = (joined.clone(), alone.clone());
        a.sort_unstable();
        b.sort_unstable();
        assert_ne!(a, b, "joined {joined:?}, alone {alone:?}");
        // The seen joins the lam: its initial form, not the isolated one.
        assert!(!joined.contains(&alone[0]), "{joined:?} {alone:?}");
    }

    #[test]
    fn arabic_runs_right_to_left() {
        let f = font();
        let l = f.layout("سلام", 40.0);
        let first = first_char_glyph(&f, "سلام");
        let rightmost = l.glyphs.iter().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        assert_eq!(rightmost.id, first, "{l:?}");
    }

    #[test]
    fn mixed_bidi_runs_order() {
        let f = font();
        let l = f.layout("اضغط Upgrade", 40.0);
        let latin = ids(&f.layout("Upgrade", 40.0));
        let all = ids(&l);
        let at = all
            .windows(latin.len())
            .position(|w| w == latin.as_slice())
            .expect("Latin run in one piece");
        let run = &l.glyphs[at..at + latin.len()];
        assert!(run.windows(2).all(|w| w[0].x < w[1].x), "{run:?}");
        let latin_right = run.last().unwrap().x;
        let arabic: Vec<&PlacedGlyph> = l
            .glyphs
            .iter()
            .enumerate()
            .filter(|(i, _)| !(at..at + latin.len()).contains(i))
            .map(|(_, g)| g)
            .collect();
        assert!(!arabic.is_empty());
        assert!(arabic.iter().all(|g| g.x > latin_right), "{l:?}");
        // The Arabic word still reads right to left: its first letter is
        // the rightmost glyph of the line.
        let first = first_char_glyph(&f, "اضغط");
        let rightmost = l.glyphs.iter().max_by(|a, b| a.x.total_cmp(&b.x)).unwrap();
        assert_eq!(rightmost.id, first, "{l:?}");
    }

    #[test]
    fn multiline_heights_add() {
        let f = font();
        let one = f.layout("a", 40.0).height;
        let two = f.layout("a\nb", 40.0).height;
        assert!(one > 0.0);
        assert!((two - 2.0 * one).abs() < 0.01, "{one} {two}");
    }

    #[test]
    fn carriage_returns_and_paragraph_separators_split_lines() {
        let f = font();
        let want = f.layout("ab\ncd", 40.0);
        for text in [
            "ab\r\ncd",
            "ab\rcd",
            "ab\u{2029}cd",
            "ab\u{85}cd",
            "ab\u{2028}cd",
        ] {
            assert_eq!(f.layout(text, 40.0), want, "{text:?}");
        }
        assert_eq!(f.layout("a\tb", 40.0), f.layout("a b", 40.0));
        // A Windows line ending is one break, not two.
        assert_eq!(f.layout("a\r\n", 40.0), f.layout("a\n", 40.0));
    }

    #[test]
    fn each_line_aligns_to_its_own_direction() {
        let f = font();
        let l = f.layout("Hello there\nسلام", 40.0);
        let baseline = l.glyphs[0].y;
        let (first, second): (Vec<_>, Vec<_>) = l.glyphs.iter().partition(|g| g.y == baseline);
        assert!(!first.is_empty() && !second.is_empty());
        let min_x = |gs: &[&PlacedGlyph]| gs.iter().map(|g| g.x).fold(f32::INFINITY, f32::min);
        // The English line starts at the left, the shorter Arabic line
        // is pushed to the right edge.
        assert!(min_x(&first).abs() < 1.0, "{first:?}");
        assert!(min_x(&second) > l.width / 3.0, "{second:?}");
    }

    #[test]
    fn outline_has_ink_above_the_baseline() {
        let f = font();
        let id = f.layout("A", 40.0).glyphs[0].id;
        let b = f.outline(id, 40.0).unwrap().bounds();
        assert!(b.top() < -20.0 && b.bottom() <= 1.0, "{b:?}");
        assert!(b.width() > 10.0);
    }

    #[test]
    fn text_box_adds_the_padding() {
        let f = font();
        let l = f.layout("Hi", LABEL_SIZE * 2.0);
        let (w, h) = text_box(&f, "Hi", 2.0);
        assert!((w - (l.width + 40.0)).abs() < 1e-3);
        assert!((h - (l.height + 24.0)).abs() < 1e-3);
    }

    #[test]
    fn bad_font_is_none() {
        assert!(TextFont::new(b"not a font").is_none());
    }
}
