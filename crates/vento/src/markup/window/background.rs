//! The Background panel (spec 3.7): the switch, Random background, the
//! preset tiles, Padding, Corners, Shadow and Size, at the end side of the
//! picture.
//!
//! The panel keeps its own choices, apart from the document's background,
//! so they survive the switch being turned off. Any change of a choice
//! turns the background on and is one document edit; Padding and Corners
//! are previewed while the slider is dragged and become one edit when it is
//! let go (closing the panel mid-drag drops the preview). The preset, the
//! two sizes, the shadow and the size are remembered in the settings on
//! commit; whether the background is on and the random seed are not. The
//! preset tiles are drawn once per window (again for another screen scale)
//! with the renderer's own fill code; the Random tile is drawn again for
//! each new seed.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use log::warn;
use slint::{
    ComponentHandle, Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, Timer, VecModel,
};
use vento_core::markup::Picture;
use vento_core::markup::background::{Aspect, Background, Preset, Shadow};
use vento_core::markup::doc::Document;
use vento_core::markup::render::{Renderer, fill_swatch};
use vento_core::settings::MarkupPrefs;

use super::super::logic::{footer_text, own_step};
use super::MarkupView;

/// The shadows, in the order the panel lists them.
const SHADOWS: [Shadow; 3] = [Shadow::None, Shadow::Soft, Shadow::Deep];
/// The sizes, in the order the panel lists them.
const ASPECTS: [Aspect; 4] = [Aspect::Auto, Aspect::Wide, Aspect::Square, Aspect::Classic];
/// A preset tile's picture size in points; `markup_background.slint` shows
/// it at this size.
const TILE_PT: (f32, f32) = (52.0, 48.0);
/// The tiles' corner radius in points, as `markup_background.slint` rounds
/// their edge.
const TILE_RADIUS_PT: f32 = 8.0;
/// Mixed into a new seed after the first 32 bits match the last one's.
const SEED_NUDGE: u64 = 0x5bd1_e995;

/// What the panel keeps for a window.
pub(super) struct BackgroundState {
    /// The panel's choices, kept while the background is off. They follow
    /// the document's background whenever it has one.
    choices: Cell<Background>,
    /// The panel has been opened in this window.
    opened: Cell<bool>,
    /// The background a Padding or Corners drag previews, until it ends.
    live: Cell<Option<Background>>,
    /// Counts new seeds, mixed into each.
    counter: Cell<u64>,
    /// The preview is asked for on the next turn of the event loop.
    relayout_pending: Cell<bool>,
    /// The tiles' pictures; they change in place.
    pictures: Rc<VecModel<Image>>,
    /// The device scale the tiles were drawn for; 0 before they are.
    tile_scale: Cell<f32>,
    /// The seed the Random tile shows.
    tile_seed: Cell<Option<u64>>,
}

impl BackgroundState {
    /// The panel state for a window whose remembered choices are `prefs`.
    pub(super) fn new(prefs: &MarkupPrefs) -> Self {
        BackgroundState {
            choices: Cell::new(choices_from_prefs(prefs)),
            opened: Cell::new(false),
            live: Cell::new(None),
            counter: Cell::new(0),
            relayout_pending: Cell::new(false),
            pictures: Rc::new(VecModel::from(vec![Image::default(); Preset::ALL.len()])),
            tile_scale: Cell::new(0.0),
            tile_seed: Cell::new(None),
        }
    }

    /// The background a drag previews, if one is under way.
    pub(super) fn live(&self) -> Option<Background> {
        self.live.get()
    }

    /// Drops the preview of a drag under way, if any.
    pub(super) fn drop_live(&self) {
        self.live.set(None);
    }

    /// The next count for a seed.
    fn next_count(&self) -> u64 {
        let n = self.counter.get().wrapping_add(1);
        self.counter.set(n);
        n
    }
}

/// The panel's choices as the settings remember them (the seed is not
/// remembered: it is 0). An unknown word reads as the default.
pub fn choices_from_prefs(prefs: &MarkupPrefs) -> Background {
    let default = Background::default();
    Background {
        preset: Preset::from_key(&prefs.bg_preset).unwrap_or(default.preset),
        seed: 0,
        padding: prefs.bg_padding,
        corners: prefs.bg_corners,
        shadow: Shadow::from_key(&prefs.bg_shadow).unwrap_or(default.shadow),
        aspect: Aspect::from_key(&prefs.bg_aspect).unwrap_or(default.aspect),
    }
    .clamped()
}

/// A seed for a new random background: the clock's `nanos` with a
/// per-window `counter` mixed in, and never one whose low 32 bits are
/// `previous`'s (the generator uses no more), so a press always shows
/// something new.
pub fn fresh_seed(nanos: u64, counter: u64, previous: u64) -> u64 {
    let seed = nanos ^ counter;
    if seed as u32 == previous as u32 {
        seed ^ SEED_NUDGE
    } else {
        seed
    }
}

/// `current` with a new random look: the Random preset on a fresh seed.
pub fn random_background(current: Background, nanos: u64, counter: u64) -> Background {
    Background {
        preset: Preset::Random,
        seed: fresh_seed(nanos, counter, current.seed),
        ..current
    }
}

/// What opening the panel does to the document: the first time in a window
/// it turns the background on with `choices`; later openings keep the state
/// as it is (even off).
pub fn open_panel(
    opened_before: bool,
    current: Option<&Background>,
    choices: Background,
) -> Option<Background> {
    (!opened_before && current.is_none()).then_some(choices)
}

/// The saved picture's size for `doc`: the frame's width and height, or
/// none without a background.
pub fn frame_size(renderer: &Renderer, doc: &Document) -> Option<(u32, u32)> {
    doc.background()?;
    let frame = renderer.placement(doc).frame;
    Some((frame.width, frame.height))
}

/// Where `preset` is among the tiles.
pub fn preset_index(preset: Preset) -> i32 {
    Preset::ALL.iter().position(|&p| p == preset).unwrap_or(0) as i32
}

/// Where `shadow` is among the choices.
pub fn shadow_index(shadow: Shadow) -> i32 {
    SHADOWS.iter().position(|&s| s == shadow).unwrap_or(0) as i32
}

/// Where `aspect` is among the choices.
pub fn aspect_index(aspect: Aspect) -> i32 {
    ASPECTS.iter().position(|&a| a == aspect).unwrap_or(0) as i32
}

/// The clock in nanoseconds since the epoch, for a seed.
fn clock_nanos() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64)
}

/// A slider's value as a whole number of units.
fn units(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// A picture for Slint.
fn image_of(p: &Picture) -> Image {
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&p.rgba, p.width, p.height);
    Image::from_rgba8(buffer)
}

impl MarkupView {
    /// Connects the panel's controls to the view, and gives the window the
    /// tiles' pictures.
    pub(super) fn connect_background(&self) {
        let window = &self.window;
        window.set_bg_pictures(ModelRc::from(self.bg.pictures.clone()));
        let this = self.this.clone();
        let with = move |f: &dyn Fn(&MarkupView)| {
            if let Some(view) = this.upgrade() {
                f(&view);
            }
        };
        {
            let with = with.clone();
            window.on_bg_toggled(move |on| with(&|v| v.bg_toggled(on)));
        }
        {
            let with = with.clone();
            window.on_bg_random(move || with(&|v| v.bg_random()));
        }
        {
            let with = with.clone();
            window.on_bg_preset_picked(move |i| {
                with(&|v| {
                    if let Some(&preset) = usize::try_from(i).ok().and_then(|i| Preset::ALL.get(i))
                    {
                        v.bg_choose(|b| b.preset = preset);
                    }
                });
            });
        }
        {
            let with = with.clone();
            window.on_bg_padding_changed(move |p| with(&|v| v.bg_slide(|b| b.padding = units(p))));
        }
        {
            let with = with.clone();
            window.on_bg_padding_released(move || with(&|v| v.bg_slide_end()));
        }
        {
            let with = with.clone();
            window.on_bg_corners_changed(move |c| with(&|v| v.bg_slide(|b| b.corners = units(c))));
        }
        {
            let with = with.clone();
            window.on_bg_corners_released(move || with(&|v| v.bg_slide_end()));
        }
        {
            let with = with.clone();
            window.on_bg_shadow_picked(move |i| {
                with(&|v| {
                    if let Some(&shadow) = usize::try_from(i).ok().and_then(|i| SHADOWS.get(i)) {
                        v.bg_choose(|b| b.shadow = shadow);
                    }
                });
            });
        }
        {
            let with = with.clone();
            window.on_bg_aspect_picked(move |i| {
                with(&|v| {
                    if let Some(&aspect) = usize::try_from(i).ok().and_then(|i| ASPECTS.get(i)) {
                        v.bg_choose(|b| b.aspect = aspect);
                    }
                });
            });
        }
        window.on_background_clicked(move || with(&|v| v.background_clicked()));
    }

    /// The Background button: opens the panel (the first time in a window
    /// with the background turned on) or closes it.
    fn background_clicked(&self) {
        if self.held() {
            return;
        }
        self.commit_text();
        self.end_drag();
        if self.window.get_bg_panel() {
            self.close_background_panel();
            return;
        }
        let first = !self.bg.opened.replace(true);
        if first {
            // The latest choices of any window, on a seed of its own.
            let remembered = choices_from_prefs(&self.ctx.settings.current().markup);
            let seed = fresh_seed(clock_nanos(), self.bg.next_count(), remembered.seed);
            self.bg.choices.set(Background { seed, ..remembered });
        }
        self.draw_swatches();
        self.window.set_bg_panel(true);
        let turn_on = open_panel(
            !first,
            self.doc.borrow().background(),
            self.bg.choices.get(),
        );
        match turn_on {
            Some(bg) => self.commit_background(Some(bg)),
            None => self.show_background(),
        }
    }

    /// Closes the panel; a drag under way is dropped with its preview.
    fn close_background_panel(&self) {
        self.window.set_bg_panel(false);
        if self.bg.live.take().is_some() {
            self.relayout();
        }
    }

    /// Makes `bg` the document's background (one edit; what is set already
    /// is none), drawn at once.
    fn commit_background(&self, bg: Option<Background>) {
        self.end_drag();
        self.commit_text();
        self.bg.live.set(None);
        own_step(&mut self.doc.borrow_mut(), |doc| doc.set_background(bg));
        self.changed();
    }

    /// Whether the picture is held (the closing question shows or a save
    /// runs): the panel then shows the document's background again instead
    /// of changing it.
    fn bg_held(&self) -> bool {
        if !self.held() {
            return false;
        }
        self.show_background();
        true
    }

    /// The switch: on puts the panel's choices behind the picture, off
    /// takes the background away (the choices stay for the next time).
    fn bg_toggled(&self, on: bool) {
        if self.bg_held() {
            return;
        }
        self.commit_background(on.then(|| self.bg.choices.get()));
    }

    /// Random background: a new look, selected, with the background on.
    fn bg_random(&self) {
        if self.bg_held() {
            return;
        }
        let count = self.bg.next_count();
        let nanos = clock_nanos();
        self.bg_choose(|b| *b = random_background(*b, nanos, count));
    }

    /// Changes the panel's choices with `f`: the background goes on with
    /// them (one edit) and they are remembered.
    fn bg_choose(&self, f: impl FnOnce(&mut Background)) {
        if self.bg_held() {
            return;
        }
        let mut bg = self.bg.choices.get();
        f(&mut bg);
        let bg = bg.clamped();
        self.bg.choices.set(bg);
        self.remember(|p| {
            p.bg_preset = bg.preset.key().to_owned();
            p.bg_padding = bg.padding;
            p.bg_corners = bg.corners;
            p.bg_shadow = bg.shadow.key().to_owned();
            p.bg_aspect = bg.aspect.key().to_owned();
        });
        self.commit_background(Some(bg));
    }

    /// A Padding or Corners slider moved: `f` changes what is previewed;
    /// nothing is an edit until it is let go.
    fn bg_slide(&self, f: impl FnOnce(&mut Background)) {
        if self.bg_held() {
            return;
        }
        let mut bg = self.bg.live.get().unwrap_or_else(|| self.bg.choices.get());
        f(&mut bg);
        let bg = bg.clamped();
        self.bg.live.set(Some(bg));
        self.show_background();
        self.request_preview();
    }

    /// The slider is let go: the previewed background is the choice.
    fn bg_slide_end(&self) {
        if self.bg_held() {
            return;
        }
        let Some(live) = self.bg.live.get() else {
            return;
        };
        self.bg_choose(|b| *b = live);
    }

    /// Draws the preview on the next turn of the event loop: the moves of a
    /// drag that arrive together are drawn once.
    fn request_preview(&self) {
        if self.bg.relayout_pending.replace(true) {
            return;
        }
        let this = self.this.clone();
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(view) = this.upgrade()
                && view.bg.relayout_pending.replace(false)
            {
                view.relayout();
            }
        });
    }

    /// Shows the panel's choices (the previewed ones during a drag) in the
    /// window. The document's background, when it has one, is the choice.
    pub(super) fn show_background(&self) {
        if !self.bg.opened.get() {
            return;
        }
        if let Some(bg) = self.doc.borrow().background() {
            self.bg.choices.set(*bg);
        }
        let shown = self.bg.live.get().unwrap_or_else(|| self.bg.choices.get());
        let w = &self.window;
        w.set_bg_on(self.doc.borrow().background().is_some());
        w.set_bg_preset(preset_index(shown.preset));
        w.set_bg_padding(f32::from(shown.padding));
        w.set_bg_corners(f32::from(shown.corners));
        w.set_bg_shadow(shadow_index(shown.shadow));
        w.set_bg_aspect(aspect_index(shown.aspect));
        self.draw_swatches();
    }

    /// Draws the preset tiles for this screen's scale, unless they are
    /// drawn for it: once per window, again after a move to a screen of
    /// another scale. The Random tile is drawn again for a new seed.
    pub(super) fn draw_swatches(&self) {
        let scale = self.window.window().scale_factor();
        let all = self.bg.tile_scale.get() != scale;
        let seed = self.bg.choices.get().seed;
        if !all && self.bg.tile_seed.get() == Some(seed) {
            return;
        }
        let w = (TILE_PT.0 * scale).round().max(1.0) as u32;
        let h = (TILE_PT.1 * scale).round().max(1.0) as u32;
        for (i, preset) in Preset::ALL.iter().enumerate() {
            if !all && *preset != Preset::Random {
                continue;
            }
            match fill_swatch(&preset.fill(seed), w, h, TILE_RADIUS_PT * scale) {
                Some(p) => self.bg.pictures.set_row_data(i, image_of(&p)),
                None => warn!("the {} tile could not be drawn", preset.key()),
            }
        }
        self.bg.tile_scale.set(scale);
        self.bg.tile_seed.set(Some(seed));
    }

    /// Whether the tiles have been drawn (the panel was opened).
    pub(super) fn swatches_drawn(&self) -> bool {
        self.bg.tile_scale.get() != 0.0
    }

    /// The footer: the edit count and, with a background, the saved size.
    pub(super) fn footer_for(&self, doc: &Document) -> String {
        footer_text(doc.edit_count(), frame_size(&self.renderer.borrow(), doc))
    }
}

#[cfg(test)]
mod tests {
    use vento_core::markup::Picture;

    use super::super::super::logic::footer_text;
    use super::*;

    fn flat(width: u32, height: u32) -> Picture {
        Picture {
            width,
            height,
            rgba: vec![128; width as usize * height as usize * 4],
        }
    }

    #[test]
    fn first_open_turns_background_on() {
        let choices = Background::default();
        assert_eq!(open_panel(false, None, choices), Some(choices));
    }

    #[test]
    fn second_open_keeps_state() {
        let choices = Background::default();
        // Off by the switch or by undo: it stays off.
        assert_eq!(open_panel(true, None, choices), None);
        // On: nothing to do.
        assert_eq!(open_panel(true, Some(&choices), choices), None);
    }

    #[test]
    fn footer_size_text() {
        let renderer = Renderer::new(flat(1000, 600));
        let mut doc = Document::new(1000, 600);
        assert_eq!(frame_size(&renderer, &doc), None);
        assert_eq!(footer_text(0, frame_size(&renderer, &doc)), "0 edits");
        doc.set_background(Some(Background::default()));
        let size = frame_size(&renderer, &doc);
        assert_eq!(size, Some((1112, 712)));
        let text = footer_text(doc.edit_count(), size);
        assert!(text.contains("1112 × 712"), "{text}");
        assert_eq!(text, "1 edit · 1112 × 712 px");
    }

    #[test]
    fn random_press_changes_seed_and_selects_random() {
        let before = Background {
            preset: Preset::Ocean,
            seed: 41,
            padding: 80,
            ..Background::default()
        };
        let after = random_background(before, 1_700_000_000_123_456_789, 1);
        assert_eq!(after.preset, Preset::Random);
        assert_ne!(after.seed as u32, before.seed as u32);
        // The other choices stay.
        assert_eq!(after.padding, 80);
        assert_eq!(after.shadow, before.shadow);
        // The same clock reading with the next count is another seed.
        let next = random_background(after, 1_700_000_000_123_456_789, 2);
        assert_ne!(next.seed as u32, after.seed as u32);
    }

    #[test]
    fn a_seed_never_repeats_the_previous_one() {
        let nanos = 5_000;
        let counter = 3;
        let previous = nanos ^ counter;
        assert_ne!(fresh_seed(nanos, counter, previous) as u32, previous as u32);
    }

    #[test]
    fn choices_follow_the_settings() {
        assert_eq!(
            choices_from_prefs(&MarkupPrefs::default()),
            Background::default()
        );
        let prefs = MarkupPrefs {
            bg_preset: "ocean".into(),
            bg_padding: 90,
            bg_corners: 4,
            bg_shadow: "deep".into(),
            bg_aspect: "1:1".into(),
            ..MarkupPrefs::default()
        };
        let bg = choices_from_prefs(&prefs);
        assert_eq!(bg.preset, Preset::Ocean);
        assert_eq!((bg.padding, bg.corners), (90, 4));
        assert_eq!((bg.shadow, bg.aspect), (Shadow::Deep, Aspect::Square));
        // Unknown words read as the defaults.
        let odd = MarkupPrefs {
            bg_preset: "x".into(),
            bg_shadow: "x".into(),
            bg_aspect: "x".into(),
            ..MarkupPrefs::default()
        };
        assert_eq!(choices_from_prefs(&odd), Background::default());
    }

    #[test]
    fn indexes_follow_the_lists() {
        assert_eq!(preset_index(Preset::Random), 0);
        assert_eq!(preset_index(Preset::Vento), 7);
        assert_eq!(shadow_index(Shadow::None), 0);
        assert_eq!(shadow_index(Shadow::Deep), 2);
        assert_eq!(aspect_index(Aspect::Auto), 0);
        assert_eq!(aspect_index(Aspect::Classic), 3);
    }
}
