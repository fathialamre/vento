//! The colour popover: the wheel, the Brightness and Opacity sliders, the
//! Hex field and the eyedropper.
//!
//! A pick on the wheel, a drag of a slider or a hex code being typed is
//! kept apart from the committed colour until it ends: the popover shows
//! it at once (knob, swatch, hex code), and the colour becomes the drawing
//! colour, first among the recent ones and the selected shape's, as one
//! step when the button goes up. The eyedropper reads the original
//! picture, never the drawing on it.

use std::cell::Cell;

use log::debug;
use slint::{ComponentHandle, Image};
use vento_core::markup::Picture;
use vento_core::markup::color::{Hsv, Rgba, wheel_pick, wheel_point};
use vento_core::markup::render::Placement;
use vento_core::markup::shape::Style;

use super::super::logic::{in_crop, to_picture};
use super::super::wheel_img::wheel;
use super::{MarkupView, slint_color};

/// The wheel's width and height in points; `markup_colour.slint` draws it
/// at this size.
const WHEEL_PT: f32 = 200.0;

/// What the popover shows while a colour or an opacity is being picked,
/// kept apart from the committed ones until the pick ends.
pub(super) struct ColourState {
    /// The colour on the wheel and the sliders; hue and saturation are kept
    /// when the brightness takes the colour to black or grey.
    hsv: Cell<Hsv>,
    /// The opacity on its slider, in percent.
    opacity: Cell<u8>,
    /// A colour has been picked and not committed yet.
    colour_live: Cell<bool>,
    /// An opacity has been picked and not committed yet.
    opacity_live: Cell<bool>,
    /// The device scale the wheel's picture was drawn for; 0 before it is.
    wheel_scale: Cell<f32>,
    /// A valid hex code is being typed: the field is not written to.
    typing: Cell<bool>,
}

impl ColourState {
    /// The popover state for a window drawing in `colour`.
    pub(super) fn new(colour: Rgba) -> Self {
        ColourState {
            hsv: Cell::new(Hsv::from_rgba(colour)),
            opacity: Cell::new(100),
            colour_live: Cell::new(false),
            opacity_live: Cell::new(false),
            wheel_scale: Cell::new(0.0),
            typing: Cell::new(false),
        }
    }

    /// The wheel or the Brightness slider picks `hsv`.
    fn pick(&self, hsv: Hsv) {
        self.hsv.set(hsv);
        self.colour_live.set(true);
    }

    /// The Opacity slider picks `opacity`.
    fn pick_opacity(&self, opacity: u8) {
        self.opacity.set(opacity);
        self.opacity_live.set(true);
    }

    /// The pick ends: the colour to make the drawing colour, if one was
    /// picked since the last commit and it is not `committed` already.
    fn colour_to_commit(&self, committed: Rgba) -> Option<Rgba> {
        if !self.colour_live.replace(false) {
            return None;
        }
        let colour = self.hsv.get().to_rgba(255);
        (colour != committed).then_some(colour)
    }

    /// As [`ColourState::colour_to_commit`], for the opacity.
    fn opacity_to_commit(&self, committed: u8) -> Option<u8> {
        if !self.opacity_live.replace(false) {
            return None;
        }
        let opacity = self.opacity.get();
        (opacity != committed).then_some(opacity)
    }

    /// Takes the committed `style` as what the popover shows: the colour
    /// stays where the wheel had it when it is the same (so its hue
    /// survives a trip through black), else it is placed afresh.
    fn show(&self, style: Style) {
        let shown = Rgba {
            a: 255,
            ..style.color
        };
        if self.hsv.get().to_rgba(255) != shown {
            self.hsv.set(Hsv::from_rgba(shown));
        }
        self.opacity.set(style.opacity);
    }

    /// The popover closed: a pick not committed is dropped, and a release
    /// that comes late commits nothing.
    fn discard(&self, style: Style) {
        self.colour_live.set(false);
        self.opacity_live.set(false);
        self.show(style);
    }
}

/// The colour of the original `picture` at picture point `p`, or none
/// outside it. A point on the far edge counts as the last pixel.
pub fn sample(picture: &Picture, p: (f32, f32)) -> Option<Rgba> {
    let (w, h) = (picture.width, picture.height);
    if !(p.0 >= 0.0 && p.1 >= 0.0 && p.0 <= w as f32 && p.1 <= h as f32) || w == 0 || h == 0 {
        return None;
    }
    let x = (p.0.floor() as u32).min(w - 1);
    let y = (p.1.floor() as u32).min(h - 1);
    let at = (y as usize * w as usize + x as usize) * 4;
    let px = picture.rgba.get(at..at + 4)?;
    Some(Rgba {
        r: px[0],
        g: px[1],
        b: px[2],
        a: px[3],
    })
}

/// The colour of the original `picture` under view point `p`, in points
/// from the shown frame's top-left at `display` points per picture pixel
/// (`place` is what the renderer placed: the crop and the frame round it).
/// A point on the background, or on a part cropped away, is none.
pub fn pick_colour(
    picture: &Picture,
    place: &Placement,
    display: f32,
    p: (f32, f32),
) -> Option<Rgba> {
    let at = to_picture(place, display, p);
    if in_crop(place, at) {
        sample(picture, at)
    } else {
        None
    }
}

/// The colour a hex field's text means: `#rrggbb`, spaces around it
/// ignored; anything else is none.
pub fn hex_colour(text: &str) -> Option<Rgba> {
    Rgba::from_hex(text.trim())
}

/// `hsv` with the brightness a slider at `percent` asks for.
pub fn with_brightness(hsv: Hsv, percent: f32) -> Hsv {
    Hsv {
        v: (percent / 100.0).clamp(0.0, 1.0),
        ..hsv
    }
}

/// The opacity, 10..=100, a slider at `percent` asks for.
pub fn opacity_for(percent: f32) -> u8 {
    percent.round().clamp(10.0, 100.0) as u8
}

impl MarkupView {
    /// Connects the popover's controls to the view.
    pub(super) fn connect_colour(&self) {
        let window = &self.window;
        let this = self.this.clone();
        let with = move |f: &dyn Fn(&MarkupView)| {
            if let Some(view) = this.upgrade() {
                f(&view);
            }
        };
        {
            let with = with.clone();
            window.on_wheel_picked(move |fx, fy| with(&|v| v.wheel_picked(fx, fy)));
        }
        {
            let with = with.clone();
            window.on_wheel_released(move || with(&|v| v.commit_colour()));
        }
        {
            let with = with.clone();
            window.on_bright_changed(move |pc| with(&|v| v.bright_changed(pc)));
        }
        {
            let with = with.clone();
            window.on_bright_released(move || with(&|v| v.commit_colour()));
        }
        {
            let with = with.clone();
            window.on_opacity_changed(move |pc| with(&|v| v.opacity_changed(pc)));
        }
        {
            let with = with.clone();
            window.on_opacity_released(move || with(&|v| v.commit_opacity()));
        }
        {
            let with = with.clone();
            window.on_hex_edited(move |t| with(&|v| v.hex_edited(&t)));
        }
        {
            let with = with.clone();
            window.on_hex_accepted(move |t| with(&|v| v.hex_accepted(&t)));
        }
        {
            let with = with.clone();
            window.on_eyedropper_clicked(move || with(&|v| v.toggle_eyedropper()));
        }
        {
            let with = with.clone();
            window.on_colour_closed(move || with(&|v| v.colour_closed()));
        }
        window.on_colour_clicked(move || with(&|v| v.colour_clicked()));
    }

    /// The Colour button: opens the popover under it, or closes it.
    fn colour_clicked(&self) {
        if self.sheet.get() {
            return;
        }
        self.commit_text();
        self.end_drag();
        if self.window.get_popup() == 2 {
            self.window.set_popup(0);
            return;
        }
        self.draw_wheel();
        self.show_colour();
        self.window.set_popup(2);
    }

    /// Draws the wheel's picture for this screen's scale, unless it is
    /// drawn for it already: once per window, again after a move to a
    /// screen of another scale.
    pub(super) fn draw_wheel(&self) {
        let scale = self.window.window().scale_factor();
        if self.colour.wheel_scale.get() == scale {
            return;
        }
        self.colour.wheel_scale.set(scale);
        let px = (WHEEL_PT * scale).round().max(1.0) as u32;
        self.window.set_wheel_image(Image::from_rgba8(wheel(px)));
    }

    /// Whether the wheel's picture has been drawn (the popover was opened).
    pub(super) fn wheel_drawn(&self) -> bool {
        self.colour.wheel_scale.get() != 0.0
    }

    /// Shows the drawing colour and opacity in the popover. A colour that
    /// did not come from the wheel (a recent colour, the eyedropper) is
    /// placed on it afresh.
    pub(super) fn show_colour(&self) {
        self.colour.show(self.style.get());
        self.paint_colour(!self.colour.typing.get());
    }

    /// The popover closed (Escape, a click outside, another tool): what was
    /// being picked and not committed is dropped, and the popover shows the
    /// committed colour again.
    fn colour_closed(&self) {
        self.colour.discard(self.style.get());
        self.paint_colour(true);
    }

    /// Writes the colour and opacity being picked into the popover; the
    /// hex code only when `with_hex` (not while it is being typed).
    fn paint_colour(&self, with_hex: bool) {
        let w = &self.window;
        let state = &self.colour;
        let hsv = state.hsv.get();
        let colour = hsv.to_rgba(255);
        let (kx, ky) = wheel_point(hsv, 1.0);
        w.set_knob_x(kx);
        w.set_knob_y(ky);
        w.set_pick_color(slint_color(colour));
        w.set_bright_pct(hsv.v * 100.0);
        w.set_opacity_pct(f32::from(state.opacity.get()));
        if with_hex {
            w.set_hex_text(colour.to_hex().into());
        }
    }

    /// A press or drag on the wheel at (`fx`, `fy`) over its radius.
    fn wheel_picked(&self, fx: f32, fy: f32) {
        if self.window.get_popup() != 2 {
            return;
        }
        let v = self.colour.hsv.get().v;
        self.colour.pick(wheel_pick(fx, fy, 1.0, v));
        self.paint_colour(true);
    }

    /// The Brightness slider asks for `percent`.
    fn bright_changed(&self, percent: f32) {
        if self.window.get_popup() != 2 {
            return;
        }
        self.colour
            .pick(with_brightness(self.colour.hsv.get(), percent));
        self.paint_colour(true);
    }

    /// The pick ends: the colour on the wheel becomes the drawing colour,
    /// if it is another.
    fn commit_colour(&self) {
        if let Some(colour) = self.colour.colour_to_commit(self.style.get().color) {
            self.set_colour(colour);
        }
    }

    /// The Opacity slider asks for `percent`.
    fn opacity_changed(&self, percent: f32) {
        if self.window.get_popup() != 2 {
            return;
        }
        self.colour.pick_opacity(opacity_for(percent));
        self.paint_colour(false);
    }

    /// The opacity slider is let go: the opacity becomes the drawing
    /// opacity, and the selected shape's (one step).
    fn commit_opacity(&self) {
        if let Some(opacity) = self.colour.opacity_to_commit(self.style.get().opacity) {
            self.set_opacity(opacity);
        }
    }

    /// Makes `opacity` (10..=100) the opacity new shapes get; a selected
    /// shape takes it.
    fn set_opacity(&self, opacity: u8) {
        self.end_drag();
        let opacity = opacity.clamp(10, 100);
        let style = Style {
            opacity,
            ..self.style.get()
        };
        self.style.set(style);
        self.remember(|p| p.opacity = opacity);
        self.show_choices();
        self.restyle_selected(|s| Style { opacity, ..s });
    }

    /// The hex field's text changed: a valid `#rrggbb` is the colour at
    /// once, anything else changes nothing and stays as typed.
    fn hex_edited(&self, text: &str) {
        let Some(colour) = hex_colour(text) else {
            return;
        };
        self.colour.hsv.set(Hsv::from_rgba(colour));
        self.colour.typing.set(true);
        self.set_colour(colour);
        self.colour.typing.set(false);
    }

    /// Enter in the hex field, or it lost the keyboard: valid text is the
    /// colour and the field shows it in full; anything else is replaced by
    /// the colour in use.
    fn hex_accepted(&self, text: &str) {
        if let Some(colour) = hex_colour(text)
            && colour != self.style.get().color
        {
            self.colour.hsv.set(Hsv::from_rgba(colour));
            self.set_colour(colour);
        }
        self.show_colour();
    }

    /// The eyedropper button: the mode on, or off.
    fn toggle_eyedropper(&self) {
        let on = !self.window.get_eyedropper();
        self.window.set_eyedropper(on);
        debug!("Markup eyedropper {}", if on { "on" } else { "off" });
    }

    /// A press on the picture area at `p` (points from its top-left)
    /// while the eyedropper is on: the pixel of the original picture under
    /// it is the colour, and the mode ends. A press outside the shown part
    /// of the picture (the margin, a cropped-away part) does nothing.
    pub(super) fn eyedrop(&self, p: (f32, f32)) {
        let fit = self.fit.get();
        let Some(place) = self.place.get() else {
            return;
        };
        let picked = pick_colour(
            self.renderer.borrow().picture(),
            &place,
            fit.display,
            (p.0 - fit.x, p.1 - fit.y),
        );
        if let Some(colour) = picked {
            self.set_colour(colour);
            self.window.set_eyedropper(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use vento_core::markup::background::Background;
    use vento_core::markup::doc::Document;
    use vento_core::markup::render::Renderer;
    use vento_core::markup::shape::{Rect, ShapeKind};

    use super::super::super::logic::to_points;
    use super::*;

    fn flat(width: u32, height: u32, c: Rgba) -> Picture {
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for _ in 0..width * height {
            rgba.extend_from_slice(&[c.r, c.g, c.b, c.a]);
        }
        Picture {
            width,
            height,
            rgba,
        }
    }

    fn hex(s: &str) -> Rgba {
        Rgba::from_hex(s).unwrap()
    }

    /// A picture whose every pixel has a colour of its own.
    fn varied(width: u32, height: u32) -> Picture {
        let mut rgba = Vec::new();
        for y in 0..height {
            for x in 0..width {
                rgba.extend_from_slice(&[
                    (x % 256) as u8,
                    (y % 256) as u8,
                    ((x / 256) * 64 + (y / 256) * 16) as u8,
                    255,
                ]);
            }
        }
        Picture {
            width,
            height,
            rgba,
        }
    }

    fn original(picture: &Picture, x: u32, y: u32) -> Rgba {
        let at = (y as usize * picture.width as usize + x as usize) * 4;
        let px = &picture.rgba[at..at + 4];
        Rgba {
            r: px[0],
            g: px[1],
            b: px[2],
            a: px[3],
        }
    }

    #[test]
    fn eyedropper_reads_original() {
        let picture = varied(1000, 600);
        let renderer = Renderer::new(picture.clone());
        let mut doc = Document::new(1000, 600);
        // A crop that does not start at the corner, a background frame
        // round it, and a blur over the point picked.
        doc.set_crop(Some(Rect {
            x: 200.0,
            y: 100.0,
            w: 500.0,
            h: 300.0,
        }));
        doc.set_background(Some(Background::default()));
        let style = Style {
            color: hex("#0000ff"),
            opacity: 100,
            width_ix: 1,
        };
        doc.add(
            ShapeKind::Blur {
                rect: Rect {
                    x: 280.0,
                    y: 130.0,
                    w: 100.0,
                    h: 60.0,
                },
            },
            style,
        );
        let place = renderer.placement(&doc);
        assert!(place.frame.pic_x > 0 && place.frame.pic_y > 0, "a margin");
        assert_eq!((place.crop.x, place.crop.y), (200, 100));
        let display = 0.5;

        // Under the blur, the view shows a mosaic block; the pick is the
        // pixel of the original, found through the frame and the crop.
        let at = (303, 151);
        let view = to_points(&place, display, (at.0 as f32 + 0.5, at.1 as f32 + 0.5));
        let picked = pick_colour(renderer.picture(), &place, display, view);
        assert_eq!(picked, Some(original(&picture, at.0, at.1)));
        let drawn = renderer.export(&doc, None).unwrap();
        let (fx, fy) = (
            at.0 - place.crop.x + place.frame.pic_x,
            at.1 - place.crop.y + place.frame.pic_y,
        );
        let i = (fy as usize * drawn.width as usize + fx as usize) * 4;
        assert_ne!(
            drawn.rgba[i..i + 3],
            [
                original(&picture, at.0, at.1).r,
                original(&picture, at.0, at.1).g,
                original(&picture, at.0, at.1).b
            ],
            "the blur changed what the view shows there"
        );

        // The corners of the shown part.
        for (x, y) in [(200, 100), (699, 399)] {
            let v = to_points(&place, display, (x as f32 + 0.5, y as f32 + 0.5));
            assert_eq!(
                pick_colour(renderer.picture(), &place, display, v),
                Some(original(&picture, x, y))
            );
        }
        // The background margin, and the picture cropped away (to the left
        // of and above the crop), give nothing.
        assert_eq!(
            pick_colour(renderer.picture(), &place, display, (1.0, 1.0)),
            None
        );
        for gone in [
            (100.5, 250.5),
            (400.5, 50.5),
            (800.5, 250.5),
            (400.5, 500.5),
        ] {
            let v = to_points(&place, display, gone);
            assert_eq!(pick_colour(renderer.picture(), &place, display, v), None);
        }
    }

    #[test]
    fn closing_the_popover_discards_the_preview() {
        let red = hex("#ff0000");
        let blue = hex("#0000ff");
        let committed = Style {
            color: red,
            opacity: 100,
            width_ix: 1,
        };
        let state = ColourState::new(red);
        state.show(committed);
        // A pick in progress, on the wheel and on the Opacity slider.
        state.pick(Hsv::from_rgba(blue));
        state.pick_opacity(40);
        assert_eq!(state.hsv.get().to_rgba(255), blue);
        // The popover closes (Escape, a click outside, a tool).
        state.discard(committed);
        assert_eq!(state.hsv.get().to_rgba(255), red, "the committed colour");
        assert_eq!(state.opacity.get(), 100);
        // A release that arrives late commits nothing.
        assert_eq!(state.colour_to_commit(hex("#00ff00")), None);
        assert_eq!(state.opacity_to_commit(80), None);
    }

    #[test]
    fn a_pick_commits_once_and_only_when_it_changes_something() {
        let red = hex("#ff0000");
        let state = ColourState::new(red);
        state.pick(Hsv::from_rgba(hex("#00ff00")));
        assert_eq!(state.colour_to_commit(red), Some(hex("#00ff00")));
        assert_eq!(state.colour_to_commit(red), None, "once per pick");
        // Back to the colour in use: nothing to commit.
        state.pick(Hsv::from_rgba(red));
        assert_eq!(state.colour_to_commit(red), None);
        state.pick_opacity(55);
        assert_eq!(state.opacity_to_commit(100), Some(55));
        state.pick_opacity(100);
        assert_eq!(state.opacity_to_commit(100), None);
    }

    #[test]
    fn sampling_picks_the_pixel_under_the_point() {
        let mut picture = flat(4, 2, hex("#000000"));
        // Pixel (3, 1) is green.
        let at = (4 + 3) * 4;
        picture.rgba[at..at + 4].copy_from_slice(&[0, 255, 0, 255]);
        assert_eq!(sample(&picture, (3.9, 1.1)), Some(hex("#00ff00")));
        assert_eq!(sample(&picture, (2.9, 1.1)), Some(hex("#000000")));
        // The far edge is the last pixel.
        assert_eq!(sample(&picture, (4.0, 2.0)), Some(hex("#00ff00")));
        assert_eq!(sample(&picture, (0.0, 0.0)), Some(hex("#000000")));
    }

    #[test]
    fn sampling_outside_the_picture_gives_nothing() {
        let picture = flat(4, 2, hex("#ffffff"));
        assert_eq!(sample(&picture, (-0.1, 1.0)), None);
        assert_eq!(sample(&picture, (1.0, 2.1)), None);
        assert_eq!(sample(&picture, (4.1, 1.0)), None);
        assert_eq!(sample(&picture, (f32::NAN, 1.0)), None);
        assert_eq!(sample(&flat(0, 0, hex("#ffffff")), (0.0, 0.0)), None);
    }

    #[test]
    fn hex_text_means_a_colour_only_when_complete() {
        assert_eq!(hex_colour("#FF6A1A"), Some(hex("#ff6a1a")));
        assert_eq!(hex_colour("  #ff6a1a "), Some(hex("#ff6a1a")));
        assert_eq!(hex_colour("#ff6a1"), None);
        assert_eq!(hex_colour("ff6a1a"), None);
        assert_eq!(hex_colour("#ff6a1g"), None);
        assert_eq!(hex_colour(""), None);
    }

    #[test]
    fn brightness_keeps_hue_and_saturation() {
        let hsv = Hsv {
            h: 210.0,
            s: 0.6,
            v: 1.0,
        };
        let dim = with_brightness(hsv, 40.0);
        assert_eq!((dim.h, dim.s), (210.0, 0.6));
        assert!((dim.v - 0.4).abs() < 1e-6);
        assert_eq!(with_brightness(hsv, 0.0).v, 0.0);
        assert_eq!(with_brightness(hsv, 250.0).v, 1.0);
        assert_eq!(with_brightness(hsv, -5.0).v, 0.0);
    }

    #[test]
    fn opacity_stays_between_10_and_100() {
        assert_eq!(opacity_for(0.0), 10);
        assert_eq!(opacity_for(9.4), 10);
        assert_eq!(opacity_for(55.4), 55);
        assert_eq!(opacity_for(55.6), 56);
        assert_eq!(opacity_for(400.0), 100);
    }
}
