//! The Markup window's tools, in toolbar order, with their settings keys.

/// A tool of the Markup window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    /// Click a shape to select it; drag to move it or one of its handles.
    Select,
    /// Drag the part of the picture to keep.
    Crop,
    /// Freehand strokes with the current brush.
    Brush,
    /// A line with a head at its end.
    Arrow,
    /// A rectangle outline.
    Box,
    /// An ellipse outline.
    Circle,
    /// A plain straight line.
    Line,
    /// A numbered badge per click.
    Step,
    /// A text label.
    Text,
    /// A pixelated area.
    Blur,
}

impl Tool {
    /// Every tool, in toolbar order (also their index in the window).
    pub const ALL: [Tool; 10] = [
        Tool::Select,
        Tool::Crop,
        Tool::Brush,
        Tool::Arrow,
        Tool::Box,
        Tool::Circle,
        Tool::Line,
        Tool::Step,
        Tool::Text,
        Tool::Blur,
    ];

    /// The tool's settings key: `"select"`, `"crop"`, `"brush"`, `"arrow"`,
    /// `"box"`, `"circle"`, `"line"`, `"step"`, `"text"` or `"blur"`.
    pub fn key(self) -> &'static str {
        match self {
            Tool::Select => "select",
            Tool::Crop => "crop",
            Tool::Brush => "brush",
            Tool::Arrow => "arrow",
            Tool::Box => "box",
            Tool::Circle => "circle",
            Tool::Line => "line",
            Tool::Step => "step",
            Tool::Text => "text",
            Tool::Blur => "blur",
        }
    }

    /// The tool with the given settings key, if there is one.
    pub fn from_key(key: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|t| t.key() == key)
    }

    /// The tool's place in [`Tool::ALL`].
    pub fn index(self) -> usize {
        Tool::ALL.iter().position(|&t| t == self).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip() {
        for tool in Tool::ALL {
            assert_eq!(Tool::from_key(tool.key()), Some(tool));
            assert_eq!(Tool::ALL[tool.index()], tool);
        }
        assert_eq!(Tool::from_key("pen"), None);
    }
}
