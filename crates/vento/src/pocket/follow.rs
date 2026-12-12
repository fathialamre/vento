//! The rules for an island that follows the pointer to other screens: which
//! screen it lives on, when it may move, and which screens show copies. No
//! platform calls, so every rule is tested here.

use std::time::{Duration, Instant};

use vento_core::geometry::{Point, Rect};
use vento_core::settings::IslandScreens;
use vento_platform::IslandHome;

use super::geometry::{screen_key, top_height};

/// How long the pointer must rest on another screen before the island
/// follows it there.
pub(super) const FOLLOW_SETTLE: Duration = Duration::from_millis(200);

/// Whether any screen has a real notch; without one the island never
/// follows.
pub(crate) fn has_real_notch(homes: &[IslandHome]) -> bool {
    homes.iter().any(|h| h.notch.is_some())
}

/// The home with a notch to draw where the screen has none: the same size
/// as a real notch scales to the screen's top height, centred at the top.
/// Only the live island's and the copies' own frames use it: it is never
/// given to the Settings window, `home_for` or `home_by_key`. It does reach
/// the virtual-island checks, which keeps the island there non-virtual.
pub(super) fn drawn_notch(home: &IslandHome) -> IslandHome {
    if home.notch.is_some() {
        return *home;
    }
    let top_h = top_height(home);
    let w = 180.0 * top_h / 32.0;
    IslandHome {
        notch: Some(Rect {
            x: home.screen.x + (home.screen.w - w) / 2.0,
            y: home.screen.y,
            w,
            h: top_h,
        }),
        ..*home
    }
}

/// The index of the home whose screen holds the point, or `None` over a gap.
/// A screen holds its left and top edges but not its right and bottom ones.
pub(super) fn screen_at(homes: &[IslandHome], p: Point) -> Option<usize> {
    homes.iter().position(|h| {
        let s = h.screen;
        p.x >= s.x && p.x < s.x + s.w && p.y >= s.y && p.y < s.y + s.h
    })
}

/// The screen the live island belongs on, and whether its notch is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct FollowTarget {
    /// The screen's home, with a notch (drawn if the screen has none).
    pub home: IslandHome,
    /// Whether the notch is drawn rather than the screen's own.
    pub drawn: bool,
}

/// Where the live island goes for the choice: the notch screen, or (for
/// Pointer and All) the wanted screen, falling back to the notch screen if
/// that is gone. `None` when no screen has a real notch.
pub(super) fn follow_target(
    choice: IslandScreens,
    homes: &[IslandHome],
    wanted: Option<&str>,
) -> Option<FollowTarget> {
    let real = homes.iter().find(|h| h.notch.is_some())?;
    let home = match choice {
        IslandScreens::Notch => real,
        IslandScreens::Pointer | IslandScreens::All => wanted
            .and_then(|key| homes.iter().find(|h| screen_key(&h.screen) == key))
            .unwrap_or(real),
    };
    Some(FollowTarget {
        home: drawn_notch(home),
        drawn: home.notch.is_none(),
    })
}

/// What keeps the island where it is: any one set blocks a move.
#[derive(Debug, Clone, Copy)]
pub(super) struct FollowBlock {
    /// The island is expanded.
    pub open: bool,
    /// A result with a button, or the screenshot card, is up.
    pub button_up: bool,
    /// The pointer is over the island.
    pub pointer_in: bool,
    /// Something is being dragged over the island.
    pub drag_over: bool,
    /// The island is animating.
    pub animating: bool,
}

/// Whether the island may move now: only when nothing blocks it.
pub(super) fn may_follow(b: FollowBlock) -> bool {
    !(b.open || b.button_up || b.pointer_in || b.drag_over || b.animating)
}

/// Waits for the pointer to rest on another screen before the island moves.
#[derive(Debug, Default)]
pub(super) struct Settle {
    /// The other screen the pointer is on, and since when.
    waiting: Option<(String, Instant)>,
}

impl Settle {
    /// A settle with no wait running.
    pub fn new() -> Self {
        Self::default()
    }

    /// Notes where the pointer is (`key` is None in a gap) and the live
    /// island's screen `current`. Returns the key to move to once the
    /// pointer has been on that other screen for [`FOLLOW_SETTLE`].
    pub fn observe(&mut self, key: Option<&str>, current: &str, now: Instant) -> Option<String> {
        let key = key?;
        if key == current {
            self.waiting = None;
            return None;
        }
        match &self.waiting {
            Some((k, since)) if k == key => {
                if now.duration_since(*since) >= FOLLOW_SETTLE {
                    self.waiting = None;
                    return Some(key.to_string());
                }
            }
            _ => self.waiting = Some((key.to_string(), now)),
        }
        None
    }
}

/// The homes that have a still copy: with All and a real notch somewhere,
/// every screen (a copy on the live island's screen is made too, and
/// hidden), each with a notch.
pub(super) fn copy_homes(choice: IslandScreens, homes: &[IslandHome]) -> Vec<IslandHome> {
    if choice != IslandScreens::All || !has_real_notch(homes) {
        return Vec::new();
    }
    homes.iter().map(drawn_notch).collect()
}

/// Whether `frame` fills `screen`, to within a point, as an app's full
/// screen does. A maximized (zoomed) window leaves the menu bar and does not.
pub(super) fn fills(frame: Rect, screen: Rect) -> bool {
    frame.x <= screen.x + 1.0
        && frame.y <= screen.y + 1.0
        && frame.x + frame.w >= screen.x + screen.w - 1.0
        && frame.y + frame.h >= screen.y + screen.h - 1.0
}

/// Whether any of the on-screen window `frames` fills `screen` (see
/// [`fills`]): an app is full screen there, whichever screen has the focus.
pub(super) fn covered(frames: &[Rect], screen: Rect) -> bool {
    frames.iter().any(|f| fills(*f, screen))
}

/// Whether the live island may follow the pointer onto `home`'s screen:
/// always onto a real notch; onto a screen without one only while no app
/// is full screen there (none of the on-screen `frames` fills it), as the
/// drawn notch would hide at once and leave no island in sight.
pub(super) fn may_enter(home: &IslandHome, frames: &[Rect]) -> bool {
    home.notch.is_some() || !covered(frames, home.screen)
}

/// The keys of the screens without a real notch that an app's full screen
/// covers (any of `frames` fills it), written into `out` (cleared first).
/// A screen with a real notch is never covered: its copy stays.
pub(super) fn covered_screens(homes: &[IslandHome], frames: &[Rect], out: &mut Vec<String>) {
    out.clear();
    if frames.is_empty() {
        return;
    }
    out.extend(
        homes
            .iter()
            .filter(|h| h.notch.is_none() && covered(frames, h.screen))
            .map(|h| screen_key(&h.screen)),
    );
}

/// The screens whose copy is shown: none unless the live island would show
/// its window at rest (`rests`: something in it, or news up); then all but
/// the live island's (`live_key`) and those without a real notch that an
/// app's full screen covers (`covered`). A copy on a real notch always
/// shows then.
pub(super) fn visible_copies(
    homes: &[IslandHome],
    live_key: &str,
    covered: &[String],
    rests: bool,
) -> Vec<String> {
    if !rests {
        return Vec::new();
    }
    homes
        .iter()
        .map(|h| (screen_key(&h.screen), h.notch.is_some()))
        .filter(|(key, notch)| key != live_key && (*notch || !covered.contains(key)))
        .map(|(key, _)| key)
        .collect()
}

/// The screens that have a copy: the keys of [`copy_homes`].
#[cfg(test)]
fn wanted_copies(choice: IslandScreens, homes: &[IslandHome]) -> Vec<String> {
    copy_homes(choice, homes)
        .iter()
        .map(|h| screen_key(&h.screen))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    /// The MacBook (notched) at the origin, or the HP (no notch) beside it.
    fn home(x: f64, w: f64, notch: bool) -> IslandHome {
        IslandHome {
            screen: rect(x, 0.0, w, if notch { 982.0 } else { 1080.0 }),
            notch: notch.then(|| rect(662.0, 0.0, 188.0, 38.0)),
            menu_bar_h: if notch { 38.0 } else { 24.0 },
            slot: None,
            tray_corner: None,
        }
    }

    fn mac() -> IslandHome {
        home(0.0, 1512.0, true)
    }

    fn hp() -> IslandHome {
        home(1512.0, 1920.0, false)
    }

    fn hp_key() -> String {
        screen_key(&hp().screen)
    }

    fn mac_key() -> String {
        screen_key(&mac().screen)
    }

    #[test]
    fn follow_skips_a_full_screen_without_a_notch() {
        let hp_full = [hp().screen];
        // A full screen app on the HP: the island stays where it is.
        assert!(!may_enter(&hp(), &hp_full));
        // A window that leaves the menu bar: it goes.
        let zoomed = [rect(1512.0, 24.0, 1920.0, 1056.0)];
        assert!(may_enter(&hp(), &zoomed));
        assert!(may_enter(&hp(), &[]));
        // The notch screen always takes it back, full screen or not.
        assert!(may_enter(&mac(), &[mac().screen]));
    }

    #[test]
    fn drawn_notch_size_and_place() {
        let d = drawn_notch(&hp());
        assert_eq!(
            d.notch,
            Some(rect(1512.0 + (1920.0 - 135.0) / 2.0, 0.0, 135.0, 24.0))
        );
        assert_eq!(drawn_notch(&mac()), mac());
    }

    #[test]
    fn drawn_notch_uses_fallback_top_when_bar_hidden() {
        let mut h = hp();
        h.menu_bar_h = 0.0;
        let n = drawn_notch(&h).notch.unwrap();
        assert_eq!(n.h, 32.0);
        assert_eq!(n.w, 180.0);
    }

    #[test]
    fn no_target_without_real_notch() {
        let homes = [home(0.0, 1000.0, false), home(1000.0, 1000.0, false)];
        assert_eq!(follow_target(IslandScreens::All, &homes, None), None);
    }

    #[test]
    fn notch_choice_ignores_pointer() {
        let t = follow_target(IslandScreens::Notch, &[mac(), hp()], Some(&hp_key())).unwrap();
        assert_eq!(t.home, mac());
        assert!(!t.drawn);
    }

    #[test]
    fn pointer_choice_takes_wanted_screen() {
        for c in [IslandScreens::Pointer, IslandScreens::All] {
            let t = follow_target(c, &[mac(), hp()], Some(&hp_key())).unwrap();
            assert_eq!(t.home.screen, hp().screen);
            assert!(t.drawn);
            assert!(t.home.notch.is_some());
        }
    }

    #[test]
    fn follow_target_falls_back_when_screen_gone() {
        let t = follow_target(IslandScreens::Pointer, &[mac(), hp()], Some("gone")).unwrap();
        assert_eq!(t.home, mac());
        assert!(!t.drawn);
    }

    #[test]
    fn screen_at_edges() {
        let homes = [mac(), hp()];
        assert_eq!(screen_at(&homes, Point { x: 1511.9, y: 5.0 }), Some(0));
        assert_eq!(screen_at(&homes, Point { x: 1512.0, y: 5.0 }), Some(1));
        assert_eq!(screen_at(&homes, Point { x: 5000.0, y: 5.0 }), None);
    }

    #[test]
    fn pointer_in_gap_keeps_current() {
        let t0 = Instant::now();
        let mut s = Settle::new();
        assert_eq!(s.observe(None, &mac_key(), t0), None);
        // The gap started no wait: 200 ms later on HP is only the start.
        let hp_k = hp_key();
        assert_eq!(
            s.observe(Some(&hp_k), &mac_key(), t0 + Duration::from_millis(200)),
            None
        );
    }

    #[test]
    fn may_follow_only_when_nothing_blocks() {
        let none = FollowBlock {
            open: false,
            button_up: false,
            pointer_in: false,
            drag_over: false,
            animating: false,
        };
        assert!(may_follow(none));
        assert!(!may_follow(FollowBlock { open: true, ..none }));
        assert!(!may_follow(FollowBlock {
            button_up: true,
            ..none
        }));
        assert!(!may_follow(FollowBlock {
            pointer_in: true,
            ..none
        }));
        assert!(!may_follow(FollowBlock {
            drag_over: true,
            ..none
        }));
        assert!(!may_follow(FollowBlock {
            animating: true,
            ..none
        }));
    }

    #[test]
    fn settle_ignores_short_visits() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let (m, h) = (mac_key(), hp_key());
        let mut s = Settle::new();
        assert_eq!(s.observe(Some(&h), &m, t0), None);
        assert_eq!(s.observe(Some(&m), &m, t0 + ms(150)), None);
        assert_eq!(s.observe(Some(&h), &m, t0 + ms(300)), None);
        assert_eq!(s.observe(Some(&h), &m, t0 + ms(500)), Some(h));
    }

    #[test]
    fn settle_moves_after_200ms() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let (m, h) = (mac_key(), hp_key());
        let mut s = Settle::new();
        assert_eq!(s.observe(Some(&h), &m, t0), None);
        assert_eq!(s.observe(Some(&h), &m, t0 + ms(199)), None);
        assert_eq!(s.observe(Some(&h), &m, t0 + ms(200)), Some(h));
    }

    #[test]
    fn copies_none_for_notch_and_pointer() {
        let homes = [mac(), hp()];
        for c in [IslandScreens::Notch, IslandScreens::Pointer] {
            assert!(wanted_copies(c, &homes).is_empty());
        }
    }

    #[test]
    fn copies_none_without_real_notch() {
        let plain = [home(0.0, 1000.0, false), home(1000.0, 1000.0, false)];
        assert!(wanted_copies(IslandScreens::All, &plain).is_empty());
    }

    #[test]
    fn copies_on_every_screen() {
        let homes = [mac(), hp()];
        assert_eq!(
            wanted_copies(IslandScreens::All, &homes),
            vec![mac_key(), hp_key()]
        );
        let c = copy_homes(IslandScreens::All, &homes);
        assert_eq!(c, vec![mac(), drawn_notch(&hp())]);
        assert!(c[1].notch.is_some());
    }

    #[test]
    fn copy_on_the_live_screen_is_hidden() {
        let homes = [mac(), hp()];
        assert_eq!(
            visible_copies(&homes, &mac_key(), &[], true),
            vec![hp_key()]
        );
        assert_eq!(
            visible_copies(&homes, &hp_key(), &[], true),
            vec![mac_key()]
        );
    }

    #[test]
    fn full_screen_hides_a_copy_without_a_real_notch() {
        let homes = [mac(), hp()];
        assert!(visible_copies(&homes, &mac_key(), &[hp_key()], true).is_empty());
    }

    #[test]
    fn full_screen_never_hides_a_real_notch_copy() {
        let homes = [mac(), hp()];
        let mac_k = mac_key();
        assert_eq!(
            visible_copies(&homes, &hp_key(), std::slice::from_ref(&mac_k), true),
            vec![mac_k]
        );
    }

    #[test]
    fn no_copy_shows_while_the_island_would_rest_hidden() {
        let homes = [mac(), hp()];
        assert!(visible_copies(&homes, &mac_key(), &[], false).is_empty());
        assert!(visible_copies(&homes, &hp_key(), &[], false).is_empty());
    }

    /// A second screen without a notch, right of the HP.
    fn dell() -> IslandHome {
        home(3432.0, 2560.0, false)
    }

    #[test]
    fn any_window_filling_a_plain_screen_covers_it() {
        let homes = [mac(), hp(), dell()];
        let mut out = Vec::new();
        // A full-screen video on the HP behind the front window on the
        // MacBook: the HP is covered all the same.
        let typing = rect(100.0, 60.0, 800.0, 600.0);
        covered_screens(&homes, &[typing, hp().screen], &mut out);
        assert_eq!(out, vec![hp_key()]);
        // Both plain screens full screen.
        covered_screens(&homes, &[dell().screen, hp().screen], &mut out);
        assert_eq!(out, vec![hp_key(), screen_key(&dell().screen)]);
    }

    #[test]
    fn a_window_short_of_the_screen_covers_nothing() {
        let homes = [mac(), hp()];
        let mut out = vec!["stale".to_string()];
        // Zoomed on the HP: under its menu bar.
        let zoomed = rect(1512.0, 24.0, 1920.0, 1056.0);
        covered_screens(&homes, &[zoomed], &mut out);
        assert!(out.is_empty());
        covered_screens(&homes, &[], &mut out);
        assert!(out.is_empty());
        assert!(!covered(&[zoomed], hp().screen));
        assert!(covered(&[zoomed, hp().screen], hp().screen));
    }

    #[test]
    fn full_screen_on_the_macbook_keeps_its_copy() {
        let homes = [mac(), hp()];
        let mut out = Vec::new();
        covered_screens(&homes, &[mac().screen], &mut out);
        assert!(out.is_empty());
        // The live island on the HP: the MacBook's copy still shows.
        assert_eq!(
            visible_copies(&homes, &hp_key(), &out, true),
            vec![mac_key()]
        );
    }

    #[test]
    fn a_front_window_short_of_full_screen_keeps_every_copy() {
        let homes = [mac(), hp(), dell()];
        let mut out = Vec::new();
        let front = rect(1600.0, 100.0, 1200.0, 800.0);
        covered_screens(&homes, &[front], &mut out);
        assert!(out.is_empty());
        assert_eq!(
            visible_copies(&homes, &mac_key(), &out, true),
            vec![hp_key(), screen_key(&dell().screen)]
        );
    }
}
