//! Text on pictures. For now only the font handle the renderer takes; the
//! shaping and the glyph outlines come with the text renderer.

/// A loaded font for text labels and step numbers. Without one the renderer
/// leaves Text and Step shapes out.
#[derive(Debug)]
pub struct TextFont;
