//! Still copies of the notch island on the screens the live island is not
//! on: one small window per screen, drawing the collapsed island with the
//! same wings, news and shimmer, taking no pointer.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use log::{debug, warn};
use raw_window_handle::HasWindowHandle;
use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, LogicalPosition, Timer};
use vento_platform::{IslandHome, Platform, PlatformError};

use super::geometry::{self, Panel, WING_W, screen_key};
use super::news::NewsView;
use super::{stage_index, tone_index};
use crate::ui::{Icons, IslandCopy};

/// How far the news can widen a copy's wings, as on the live island: its
/// window is as wide as that, centred on the island.
const MOST_WING: f64 = 260.0;
/// The room under a copy's island for a shimmer moment to reach into.
const ROOM_BELOW: f64 = 8.0;

/// Which screens' copies to create and which to close, so that one exists
/// for each of `want` and none for any other, given the `have` there are.
fn plan_sync(have: &[String], want: &[String]) -> (Vec<String>, Vec<String>) {
    let mut create: Vec<String> = Vec::new();
    for key in want {
        if !have.contains(key) && !create.contains(key) {
            create.push(key.clone());
        }
    }
    let close = have.iter().filter(|k| !want.contains(k)).cloned().collect();
    (create, close)
}

/// Where a new copy waits, out of sight, while its native window is made.
const PARKED: LogicalPosition = LogicalPosition {
    x: -5000.0,
    y: -5000.0,
};
/// How long a new copy stays parked, so its native window exists.
const WARM_DELAY: Duration = Duration::from_millis(200);

/// One copy: its window, and the screen it sits on.
struct CopyWindow {
    key: String,
    window: IslandCopy,
    /// The home it is drawn for, to place it again as it shows.
    home: Rc<Cell<IslandHome>>,
    /// Whether the window is to be shown; a hidden one stays made.
    shown: Rc<Cell<bool>>,
    /// Whether its native window is set up (floating, keeping its frame,
    /// taking no pointer): until then it stays parked out of sight, and
    /// shows where it belongs once set up.
    ready: Rc<Cell<bool>>,
}

/// What the live island's collapsed wings show at rest: the Pocket's count,
/// and whether the clipboard or the photo icon stands alone instead of the
/// stack and the count (an empty Pocket). Undo is left out: it is a button,
/// and buttons live on the live island only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Wings {
    count: i32,
    clip: bool,
    shot: bool,
}

/// The copies of the island on the other screens.
pub(super) struct CopyIslands {
    platform: Rc<dyn Platform>,
    copies: RefCell<Vec<CopyWindow>>,
    /// What the copies show, kept for a copy made later.
    news_on: Cell<bool>,
    news: RefCell<Option<NewsView>>,
    shimmer_style: Cell<i32>,
    shimmer_id: Cell<i32>,
    /// Whether motion is reduced, as the live island has it.
    reduce_motion: Cell<bool>,
    /// What the live island's resting wings show.
    wings: Cell<Wings>,
}

impl CopyIslands {
    pub fn new(platform: Rc<dyn Platform>) -> Self {
        Self {
            platform,
            copies: RefCell::new(Vec::new()),
            news_on: Cell::new(false),
            news: RefCell::new(None),
            shimmer_style: Cell::new(0),
            shimmer_id: Cell::new(0),
            reduce_motion: Cell::new(false),
            wings: Cell::new(Wings::default()),
        }
    }

    /// Makes, moves and closes the copies so there is one on each of
    /// `homes`' screens, drawn for its home. A made copy is hidden until
    /// [`show_only`](Self::show_only) or [`show_one`](Self::show_one) shows
    /// it.
    pub fn sync(&self, homes: &[IslandHome]) {
        let mut wanted: Vec<(String, &IslandHome)> = Vec::new();
        for home in homes {
            let key = screen_key(&home.screen);
            if !wanted.iter().any(|(k, _)| *k == key) {
                wanted.push((key, home));
            }
        }
        let want: Vec<String> = wanted.iter().map(|(k, _)| k.clone()).collect();
        let (create, close) = plan_sync(&self.keys(), &want);
        self.copies.borrow_mut().retain(|c| {
            let keep = !close.contains(&c.key);
            if !keep && let Err(e) = c.window.hide() {
                warn!("cannot close a copy of the island: {e}");
            }
            keep
        });
        for key in &create {
            if let Some((_, home)) = wanted.iter().find(|(k, _)| k == key)
                && let Some(copy) = self.make(key, home)
            {
                self.copies.borrow_mut().push(copy);
            }
        }
        for copy in self.copies.borrow().iter() {
            if let Some((_, home)) = wanted.iter().find(|(k, _)| *k == copy.key) {
                copy.home.set(**home);
                if copy.ready.get() {
                    place(&copy.window, home);
                }
            }
        }
    }

    /// Gives the copies the news, or none for `None` (or while `on` is
    /// false), only where it differs from what they show.
    pub fn show_news(&self, on: bool, view: Option<&NewsView>) {
        if self.copies.borrow().is_empty() {
            return;
        }
        let same = self.news_on.get() == on && self.news.borrow().as_ref() == view;
        if same {
            return;
        }
        self.news_on.set(on);
        *self.news.borrow_mut() = view.cloned();
        for copy in self.copies.borrow().iter() {
            self.apply_news(&copy.window);
        }
    }

    /// Sets the style of the shimmer moments the copies play (the live
    /// island's index).
    pub fn shimmer(&self, style: i32) {
        if self.shimmer_style.get() == style {
            return;
        }
        self.shimmer_style.set(style);
        for copy in self.copies.borrow().iter() {
            self.apply_shimmer(&copy.window);
        }
    }

    /// Plays one shimmer moment on every copy: a number that goes up.
    pub fn play_shimmer(&self) {
        self.shimmer_id
            .set(self.shimmer_id.get().wrapping_add(1).max(1));
        for copy in self.copies.borrow().iter() {
            self.apply_shimmer(&copy.window);
        }
    }

    /// Gives the copies what the live island's resting wings show, only
    /// when that changes, so nothing redraws at rest.
    pub fn show_wings(&self, count: i32, clip: bool, shot: bool) {
        let wings = Wings { count, clip, shot };
        if self.wings.replace(wings) == wings {
            return;
        }
        for copy in self.copies.borrow().iter() {
            apply_wings(&copy.window, wings);
        }
    }

    /// Tells the copies whether motion is reduced, only when that changes.
    pub fn set_reduce_motion(&self, reduced: bool) {
        if self.reduce_motion.replace(reduced) == reduced {
            return;
        }
        for copy in self.copies.borrow().iter() {
            copy.window.set_reduce_motion(reduced);
        }
    }

    /// Shows the copies on the screens in `visible` and hides the others,
    /// calling the window only for a copy whose state changes (showing
    /// runs the native setup again).
    pub fn show_only(&self, visible: &[String]) {
        for copy in self.copies.borrow().iter() {
            self.set_shown(copy, visible.contains(&copy.key));
        }
    }

    /// Shows the copy on the screen `key`, leaving the others as they are.
    pub fn show_one(&self, key: &str) {
        if let Some(copy) = self.copies.borrow().iter().find(|c| c.key == key) {
            self.set_shown(copy, true);
        }
    }

    /// Shows or hides `copy`, only if its state changes. A copy still
    /// being set up only notes it: it shows or hides once ready.
    fn set_shown(&self, copy: &CopyWindow, want: bool) {
        if copy.shown.replace(want) == want || !copy.ready.get() {
            return;
        }
        if want {
            // Placed while hidden, so it never shows anywhere else first.
            place(&copy.window, &copy.home.get());
            if let Err(e) = copy.window.show() {
                warn!("cannot show a copy of the island: {e}");
                copy.shown.set(false);
                return;
            }
            // A hidden window may come back as a new native one: it gets
            // its overlay settings again, and its place.
            set_up_native(self.platform.as_ref(), &copy.window);
            place(&copy.window, &copy.home.get());
        } else if let Err(e) = copy.window.hide() {
            warn!("cannot hide a copy of the island: {e}");
        }
    }

    /// Whether there is no copy.
    pub fn is_empty(&self) -> bool {
        self.copies.borrow().is_empty()
    }

    /// The screens that have a copy.
    pub fn keys(&self) -> Vec<String> {
        self.copies.borrow().iter().map(|c| c.key.clone()).collect()
    }

    /// Makes the window of the copy on `key`'s screen, drawn for `home`
    /// with what the copies show now. It is shown parked out of sight for
    /// [`WARM_DELAY`] so its native window exists, then set up to float
    /// over the menu bar, never key, keeping its frame, taking no pointer;
    /// then it hides, or moves to its place if it was asked to show.
    fn make(&self, key: &str, home: &IslandHome) -> Option<CopyWindow> {
        let window = match IslandCopy::new() {
            Ok(w) => w,
            Err(e) => {
                warn!("cannot make a copy of the island: {e}");
                return None;
            }
        };
        crate::appearance::follow(&window, crate::appearance::Look::Direction);
        window.set_wing(WING_W as f32);
        window.set_most(MOST_WING as f32);
        window.set_room(ROOM_BELOW as f32);
        place(&window, home);
        self.apply_news(&window);
        self.apply_shimmer(&window);
        apply_wings(&window, self.wings.get());
        window.set_reduce_motion(self.reduce_motion.get());
        let copy = CopyWindow {
            key: key.to_string(),
            window,
            home: Rc::new(Cell::new(*home)),
            shown: Rc::new(Cell::new(false)),
            ready: Rc::new(Cell::new(false)),
        };
        copy.window.window().set_position(PARKED);
        if let Err(e) = copy.window.show() {
            warn!("cannot make a copy of the island: {e}");
            return None;
        }
        let weak = copy.window.as_weak();
        let platform = self.platform.clone();
        let (home, shown, ready) = (copy.home.clone(), copy.shown.clone(), copy.ready.clone());
        Timer::single_shot(WARM_DELAY, move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            set_up_native(platform.as_ref(), &window);
            ready.set(true);
            if shown.get() {
                place(&window, &home.get());
            } else if let Err(e) = window.hide() {
                warn!("cannot hide a copy of the island: {e}");
            }
        });
        debug!("copy of the island made on {key}");
        Some(copy)
    }

    /// Gives `window` what the copies show of the news.
    fn apply_news(&self, window: &IslandCopy) {
        let on = self.news_on.get();
        if window.get_notch_news() != on {
            window.set_notch_news(on);
        }
        let news = self.news.borrow();
        match news.as_ref() {
            Some(v) => {
                let icons = window.global::<Icons>();
                window.set_news_stage(stage_index(v.stage));
                window.set_news_tone(tone_index(v.tone));
                window.set_news_icon(
                    v.icon
                        .map(|a| crate::wheel::action_icon(&icons, a))
                        .unwrap_or_default(),
                );
                set_text(window.get_news_text(), &v.text, |t| window.set_news_text(t));
                set_text(window.get_news_sub(), &v.sub, |t| window.set_news_sub(t));
                set_text(window.get_news_short(), &v.short_count, |t| {
                    window.set_news_short(t);
                });
                // A copy never has a button.
                set_text(window.get_news_button(), "", |t| window.set_news_button(t));
                if window.get_news_quiet() {
                    window.set_news_quiet(false);
                }
                let extra = i32::try_from(v.extra).unwrap_or(i32::MAX);
                if window.get_news_extra() != extra {
                    window.set_news_extra(extra);
                }
            }
            None => {
                if window.get_news_stage() != 0 {
                    window.set_news_stage(0);
                }
            }
        }
    }

    /// Gives `window` the shimmer's style, and its moment to play.
    fn apply_shimmer(&self, window: &IslandCopy) {
        let style = self.shimmer_style.get();
        if window.get_shimmer_style() != style {
            window.set_shimmer_style(style);
        }
        let id = self.shimmer_id.get();
        if window.get_shimmer_id() != id {
            window.set_shimmer_id(id);
        }
    }
}

/// Floats the copy's native window over the menu bar, keeps it from
/// taking key focus, keeps its frame, and has it take no pointer: an
/// empty input shape where the platform has one, and no hit-testing
/// (macOS has no input shape; clicks then fall through the whole
/// window). Run after every show, as the native window may be a new
/// one.
fn set_up_native(platform: &dyn Platform, window: &IslandCopy) {
    match window.window().window_handle().window_handle() {
        Ok(handle) => {
            let raw = handle.as_raw();
            if let Err(e) = platform.make_overlay(raw) {
                warn!("cannot float a copy of the island: {e}");
            }
            if let Err(e) = platform.make_non_key(raw) {
                warn!("cannot keep a copy of the island from taking key focus: {e}");
            }
            if let Err(e) = platform.keep_window_frame(raw) {
                warn!("cannot keep a copy of the island's frame: {e}");
            }
            match platform.set_input_rects(raw, &[]) {
                Ok(()) | Err(PlatformError::Unsupported) => {}
                Err(e) => warn!("cannot give a copy of the island no input shape: {e}"),
            }
        }
        Err(e) => warn!("a copy of the island has no native window: {e}"),
    }
    match window
        .window()
        .with_winit_window(|w| w.set_cursor_hittest(false))
    {
        Some(Ok(())) => {}
        Some(Err(e)) => warn!("cannot make a copy of the island take no pointer: {e}"),
        None => warn!("a copy of the island has no native window for hit-testing"),
    }
}

/// Sizes the copy for `home` and puts it where its island belongs: the
/// window centred on the collapsed island, at its top.
fn place(window: &IslandCopy, home: &IslandHome) {
    let f = geometry::frames(home, Panel::List);
    let (notch_w, top_h) = (f.notch_w as f32, f.top_h as f32);
    if window.get_notch_w() != notch_w {
        window.set_notch_w(notch_w);
    }
    if window.get_top_h() != top_h {
        window.set_top_h(top_h);
    }
    let width = f.notch_w + 2.0 * MOST_WING;
    let x = f.collapsed.x + f.collapsed.w / 2.0 - width / 2.0;
    let pos = LogicalPosition::new(x as f32, f.collapsed.y as f32);
    let w = window.window();
    if w.position().to_logical(w.scale_factor()) != pos {
        w.set_position(pos);
    }
}

/// Gives `window` what the resting wings show, only where it differs.
fn apply_wings(window: &IslandCopy, wings: Wings) {
    if window.get_count() != wings.count {
        window.set_count(wings.count);
    }
    if window.get_clip_wing() != wings.clip {
        window.set_clip_wing(wings.clip);
    }
    if window.get_shot_wing() != wings.shot {
        window.set_shot_wing(wings.shot);
    }
}

/// Calls `set` with `new` unless the window already has it.
fn set_text(current: slint::SharedString, new: &str, set: impl FnOnce(slint::SharedString)) {
    if current.as_str() != new {
        set(new.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(k: &[&str]) -> Vec<String> {
        k.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn copies_drop_gone_screens() {
        let (create, close) = plan_sync(&keys(&["a", "b"]), &keys(&["b", "c"]));
        assert_eq!(create, keys(&["c"]));
        assert_eq!(close, keys(&["a"]));
    }
}
