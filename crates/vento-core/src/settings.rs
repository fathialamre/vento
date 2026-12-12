//! User settings stored as TOML.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use directories::ProjectDirs;
use log::warn;
use serde::{Deserialize, Serialize};

use crate::actions::ActionId;
use crate::awake;
use crate::durable;
use crate::geometry::{Layout, MAX_ACTIONS};
use crate::markup::background::{Aspect, Preset, Shadow};
use crate::markup::color::{Recent, Rgba};
use crate::markup::shape::Brush;
use crate::markup::tool::Tool;
use crate::paths::PathFormat;
use crate::rename::{Order, OrderBy, RenameMemory, Rule};
use crate::trigger::{Modifier, Modifiers};

/// Whether the panels and windows use a light or dark look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    /// Follow the light or dark look of the system.
    #[default]
    System,
    Light,
    Dark,
}

/// The colours of the Quick panel and the Settings window, each in a light
/// and a dark version. The wheel, the Pocket and toasts keep their own look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeName {
    /// White or black with neutral greys and Vento's orange.
    #[default]
    Vento,
    Github,
    Catppuccin,
    RosePine,
    TokyoNight,
    Gruvbox,
    Nord,
}

impl ThemeName {
    /// Every theme, in the order the Settings window lists them.
    pub const ALL: [Self; 7] = [
        Self::Vento,
        Self::Github,
        Self::Catppuccin,
        Self::RosePine,
        Self::TokyoNight,
        Self::Gruvbox,
        Self::Nord,
    ];

    /// The name the Settings window shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::Vento => "Vento",
            Self::Github => "GitHub",
            Self::Catppuccin => "Catppuccin",
            Self::RosePine => "Rosé Pine",
            Self::TokyoNight => "Tokyo Night",
            Self::Gruvbox => "Gruvbox",
            Self::Nord => "Nord",
        }
    }
}

/// What the island's Pocket view opens on. Its bottom bar switches between
/// the two while it is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PocketView {
    /// The items grouped by kind, a row of tiles per kind.
    #[default]
    Kinds,
    /// Every item, one row each.
    List,
}

impl PocketView {
    /// Every view, in the order the Settings window lists them.
    pub const ALL: [Self; 2] = [Self::Kinds, Self::List];
}

/// Which island the screen shows: a drawn one that stands in for a notch, or
/// the classic one that grows out of the real notch. A new install starts on
/// the virtual one through the Welcome setup
/// ([`crate::welcome::first_settings`]); anything else without the key, such
/// as a missing or older settings file, keeps the classic one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandMode {
    /// A drawn island at the top of the screen.
    Virtual,
    /// The island that grows out of the notch.
    #[default]
    Classic,
}

impl IslandMode {
    /// Every mode, in the order the Settings window lists them.
    pub const ALL: [Self; 2] = [Self::Virtual, Self::Classic];
}

/// Where the virtual island sits along the top edge of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandPlace {
    /// Against the left side.
    Left,
    /// In the middle; `"center"` is read as well.
    #[default]
    #[serde(alias = "center")]
    Centre,
    /// Against the right side.
    Right,
}

impl IslandPlace {
    /// Every place, in the order the Settings window lists them.
    pub const ALL: [Self; 3] = [Self::Left, Self::Centre, Self::Right];
}

/// Where the virtual island sits: against a side, or at a free spot the user
/// dragged it to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandSpot {
    /// Against the left side, in the middle or against the right side.
    Side(IslandPlace),
    /// A free spot, in permille of the screen width (0..=1000).
    Free(u16),
}

impl IslandSpot {
    /// The spot from the stored pair: a free spot wins over `place`, kept
    /// between 0 and 1; no value, or one that is not a number, means `place`.
    pub fn from_parts(place: IslandPlace, free: Option<f64>) -> IslandSpot {
        match free {
            Some(f) if !f.is_nan() => IslandSpot::Free((f.clamp(0.0, 1.0) * 1000.0).round() as u16),
            _ => IslandSpot::Side(place),
        }
    }

    /// The pair to store. A free spot comes with [`IslandPlace::Centre`], a
    /// placeholder that is never shown while the free value is there.
    pub fn parts(self) -> (IslandPlace, Option<f64>) {
        match self {
            IslandSpot::Side(place) => (place, None),
            IslandSpot::Free(pm) => (IslandPlace::Centre, Some(f64::from(pm.min(1000)) / 1000.0)),
        }
    }
}

/// The place the virtual island has on one screen.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct ScreenPlace {
    /// The side, when there is no free spot.
    pub place: IslandPlace,
    /// A free spot as a fraction of the screen width, 0 to 1.
    #[serde(deserialize_with = "lenient_free")]
    pub free: Option<f64>,
}

/// `value` as a free spot: a number kept between 0 and 1; anything else
/// (NaN, a word) is no free spot.
fn free_of(value: &toml::Value) -> Option<f64> {
    let f = match value {
        toml::Value::Float(f) => *f,
        toml::Value::Integer(i) => *i as f64,
        _ => return None,
    };
    (!f.is_nan()).then(|| f.clamp(0.0, 1.0))
}

/// Reads a free spot, taking a value that is not a number as none instead of
/// failing the whole file.
fn lenient_free<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<f64>, D::Error> {
    Ok(free_of(&toml::Value::deserialize(d)?))
}

/// Reads the place of each screen, dropping an entry that cannot be read (and
/// everything when the value is not a table) instead of failing the whole file.
fn lenient_places<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<BTreeMap<String, ScreenPlace>, D::Error> {
    let toml::Value::Table(table) = toml::Value::deserialize(d)? else {
        warn!("ignoring island_places: not a table");
        return Ok(BTreeMap::new());
    };
    let mut places = BTreeMap::new();
    for (screen, entry) in table {
        match entry.try_into::<ScreenPlace>() {
            Ok(place) => {
                places.insert(screen, place);
            }
            Err(e) => warn!("ignoring the island place of screen {screen}: {e}"),
        }
    }
    Ok(places)
}

/// How the virtual island looks while it rests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandShape {
    /// A pill under the top edge.
    #[default]
    Island,
    /// A small circle.
    Circle,
}

impl IslandShape {
    /// Every shape, in the order the Settings window lists them.
    pub const ALL: [Self; 2] = [Self::Island, Self::Circle];
}

/// Reads [`IslandShape`], taking a value it does not know as the default
/// instead of failing the whole file.
fn lenient_shape<'de, D: serde::Deserializer<'de>>(d: D) -> Result<IslandShape, D::Error> {
    let text = String::deserialize(d)?;
    Ok(match text.as_str() {
        "circle" => IslandShape::Circle,
        _ => IslandShape::Island,
    })
}

/// Which screens the notch island shows on, while a screen with a notch is
/// connected: there only, the one the pointer is on, or that one and a still
/// copy on every other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandScreens {
    /// Only the screen with a notch.
    #[default]
    Notch,
    /// The screen the pointer is on.
    Pointer,
    /// Every screen.
    All,
}

impl IslandScreens {
    /// Every choice, in the order the Settings window lists them.
    pub const ALL: [Self; 3] = [Self::Notch, Self::Pointer, Self::All];
}

/// Reads [`IslandScreens`], taking a value it does not know as the default
/// instead of failing the whole file.
fn lenient_screens<'de, D: serde::Deserializer<'de>>(d: D) -> Result<IslandScreens, D::Error> {
    let text = String::deserialize(d)?;
    Ok(match text.as_str() {
        "pointer" => IslandScreens::Pointer,
        "all" => IslandScreens::All,
        _ => IslandScreens::Notch,
    })
}

/// The shimmer the virtual island plays now and then while it rests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShimmerStyle {
    /// No shimmer.
    Off,
    /// A band of light crossing the island.
    #[default]
    Sweep,
    /// A bright spot running once around the edge.
    EdgeRun,
    /// The edge glowing softly and fading.
    Halo,
    /// A few tiny sparks twinkling on the island.
    Sparkle,
    /// The island stretching and settling, as if it were liquid.
    Liquid,
}

impl ShimmerStyle {
    /// Every style, in the order the Settings window lists them.
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Sweep,
        Self::EdgeRun,
        Self::Halo,
        Self::Sparkle,
        Self::Liquid,
    ];
}

/// How often the shimmer plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShimmerEvery {
    /// About every ten minutes.
    Rarely,
    /// About every two minutes.
    #[default]
    Sometimes,
    /// About every half minute.
    Often,
}

impl ShimmerEvery {
    /// Every choice, in the order the Settings window lists them.
    pub const ALL: [Self; 3] = [Self::Rarely, Self::Sometimes, Self::Often];

    /// The time between two shimmers.
    pub fn period(self) -> Duration {
        Duration::from_secs(match self {
            Self::Rarely => 600,
            Self::Sometimes => 120,
            Self::Often => 30,
        })
    }
}

/// Reads [`ShimmerStyle`], taking any value it does not know (a word or not)
/// as the default instead of failing the whole file.
fn lenient_shimmer<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ShimmerStyle, D::Error> {
    let value = toml::Value::deserialize(d)?;
    Ok(value.try_into().unwrap_or_default())
}

/// Reads [`ShimmerEvery`], taking any value it does not know (a word or not)
/// as the default instead of failing the whole file.
fn lenient_shimmer_every<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ShimmerEvery, D::Error> {
    let value = toml::Value::deserialize(d)?;
    Ok(value.try_into().unwrap_or_default())
}

/// Bounds, step, default and presets of [`Settings::island_glass`], how solid
/// the virtual island is, in percent (100 = solid).
pub const GLASS_MIN: u32 = 10;
pub const GLASS_MAX: u32 = 100;
pub const GLASS_STEP: u32 = 5;
pub const GLASS_DEFAULT: u32 = 55;
pub const GLASS_PRESETS: [u32; 3] = [25, 55, 100];

/// `v` kept between [`GLASS_MIN`] and [`GLASS_MAX`] and rounded to the
/// nearest [`GLASS_STEP`].
pub fn clamp_glass(v: u32) -> u32 {
    let v = v.clamp(GLASS_MIN, GLASS_MAX);
    (v + GLASS_STEP / 2) / GLASS_STEP * GLASS_STEP
}

/// What the Markup window remembers between windows and restarts: the last
/// tool, brush, colour, opacity and line width, the recent colours and the
/// Background panel's choices. Whether the background is on and its random
/// seed are not remembered. Stored as flat `markup_*` keys; an invalid value
/// reads as its default and a number is kept within its range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkupPrefs {
    /// The tool the window opens on: `"select"`, `"crop"`, `"brush"`,
    /// `"arrow"`, `"box"`, `"circle"`, `"line"`, `"step"`, `"text"` or
    /// `"blur"`.
    pub tool: String,
    /// The brush kind: `"pen"`, `"marker"`, `"highlighter"`, `"pencil"` or
    /// `"neon"`.
    pub brush: String,
    /// The drawing colour, lower-case `#rrggbb`.
    pub color: String,
    /// Opacity in percent, 10..=100.
    pub opacity: u8,
    /// The line width step: 0 (thin), 1 (medium) or 2 (thick).
    pub width: u8,
    /// The recently used colours, newest first, `#rrggbb`, at most four.
    pub recent: Vec<String>,
    /// The Background panel's preset: `"random"`, `"sunset"`, `"sky"`,
    /// `"ocean"`, `"peach"`, `"pastel"`, `"graphite"` or `"vento"`.
    pub bg_preset: String,
    /// The background's padding in reference units, 16..=120.
    pub bg_padding: u8,
    /// The picture's corner radius in reference units, 0..=32.
    pub bg_corners: u8,
    /// The picture's shadow: `"none"`, `"soft"` or `"deep"`.
    pub bg_shadow: String,
    /// The background's shape: `"auto"`, `"16:9"`, `"1:1"` or `"4:3"`.
    pub bg_aspect: String,
}

impl Default for MarkupPrefs {
    fn default() -> Self {
        MarkupPrefs {
            tool: "arrow".to_owned(),
            brush: "pen".to_owned(),
            color: "#ff6a1a".to_owned(),
            opacity: 100,
            width: 1,
            recent: Recent::default().0.iter().map(Rgba::to_hex).collect(),
            bg_preset: "random".to_owned(),
            bg_padding: 56,
            bg_corners: 12,
            bg_shadow: "soft".to_owned(),
            bg_aspect: "auto".to_owned(),
        }
    }
}

/// The `markup_*` keys as they sit in the file: any TOML value, so a
/// wrong-typed one reads as its default instead of failing the whole file.
struct RawMarkup {
    tool: toml::Value,
    brush: toml::Value,
    color: toml::Value,
    opacity: toml::Value,
    width: toml::Value,
    recent: toml::Value,
    bg_preset: toml::Value,
    bg_padding: toml::Value,
    bg_corners: toml::Value,
    bg_shadow: toml::Value,
    bg_aspect: toml::Value,
}

impl From<&MarkupPrefs> for RawMarkup {
    fn from(m: &MarkupPrefs) -> Self {
        let text = |s: &str| toml::Value::String(s.to_owned());
        let number = |n: u8| toml::Value::Integer(i64::from(n));
        RawMarkup {
            tool: text(&m.tool),
            brush: text(&m.brush),
            color: text(&m.color),
            opacity: number(m.opacity),
            width: number(m.width),
            recent: toml::Value::Array(m.recent.iter().map(|c| text(c)).collect()),
            bg_preset: text(&m.bg_preset),
            bg_padding: number(m.bg_padding),
            bg_corners: number(m.bg_corners),
            bg_shadow: text(&m.bg_shadow),
            bg_aspect: text(&m.bg_aspect),
        }
    }
}

impl From<RawMarkup> for MarkupPrefs {
    fn from(raw: RawMarkup) -> Self {
        let d = MarkupPrefs::default();
        // The string when it is one of `valid`, else the default.
        let choice =
            |v: &toml::Value, valid: &dyn Fn(&str) -> bool, default: String| match v.as_str() {
                Some(s) if valid(s) => s.to_owned(),
                _ => default,
            };
        let colour = |s: &str| Rgba::from_hex(s).map(|c| c.to_hex());
        // The number kept within `lo..=hi`; the default for a non-number.
        let number = |v: &toml::Value, lo: i64, hi: i64, default: u8| match v.as_integer() {
            Some(n) => n.clamp(lo, hi) as u8,
            None => default,
        };
        let mut recent: Vec<String> = raw
            .recent
            .as_array()
            .map(|list| {
                list.iter()
                    .filter_map(|c| c.as_str().and_then(colour))
                    .take(Recent::default().0.len())
                    .collect()
            })
            .unwrap_or_default();
        if recent.is_empty() {
            recent = d.recent.clone();
        }
        MarkupPrefs {
            tool: choice(&raw.tool, &|s| Tool::from_key(s).is_some(), d.tool),
            brush: choice(&raw.brush, &|s| Brush::from_key(s).is_some(), d.brush),
            color: raw
                .color
                .as_str()
                .and_then(colour)
                .unwrap_or_else(|| d.color.clone()),
            opacity: number(&raw.opacity, 10, 100, d.opacity),
            width: number(&raw.width, 0, 2, d.width),
            recent,
            bg_preset: choice(
                &raw.bg_preset,
                &|s| Preset::from_key(s).is_some(),
                d.bg_preset,
            ),
            bg_padding: number(&raw.bg_padding, 16, 120, d.bg_padding),
            bg_corners: number(&raw.bg_corners, 0, 32, d.bg_corners),
            bg_shadow: choice(
                &raw.bg_shadow,
                &|s| Shadow::from_key(s).is_some(),
                d.bg_shadow,
            ),
            bg_aspect: choice(
                &raw.bg_aspect,
                &|s| Aspect::from_key(s).is_some(),
                d.bg_aspect,
            ),
        }
    }
}

/// User-configurable behaviour of the wheel.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// How the action cells are arranged.
    pub layout: Layout,
    /// Modifier that opens the wheel during a drag.
    pub trigger: Modifier,
    /// Whether a quick back-and-forth shake during a file drag opens the
    /// wheel too.
    pub shake_to_open: bool,
    /// Actions shown on the wheel, in order (unique, at most `MAX_ACTIONS`).
    pub actions: Vec<ActionId>,
    /// Format used by the Copy path action.
    pub copy_path_format: PathFormat,
    /// Light or dark look of the Quick panel and the Settings window. The
    /// wheel, the Pocket and toasts stay dark either way.
    pub appearance: Appearance,
    /// Colours of the Quick panel and the Settings window.
    pub theme: ThemeName,
    /// Bundle id of the terminal app to open; `None` (or an app that is not
    /// installed) means Terminal.app.
    pub terminal: Option<String>,
    /// Whether dropping a Pocket item onto a target removes it from the Pocket.
    pub pocket_remove_after_drop: bool,
    /// Whether the Pocket keeps its own copy of each dropped-in file.
    pub pocket_keep_copies: bool,
    /// What the Pocket view opens on.
    pub pocket_view: PocketView,
    /// The language of the interface: the code of one of the languages in
    /// `i18n::LANGUAGES` (`"en"`, the default, `"ar"`, `"pt_BR"`), or
    /// `"auto"` to follow the system's. Any other value means English; see
    /// `i18n::resolve`.
    pub language: String,
    /// Global shortcut that shows the Pocket, e.g. `"ctrl+alt+p"`; see
    /// [`parse_shortcut`].
    pub pocket_shortcut: String,
    /// Whether copies are recorded into the Clipboard history.
    pub clipboard_history: bool,
    /// Which island is shown; see [`IslandMode`] for who starts on which.
    pub island_mode: IslandMode,
    /// Where the virtual island sits along the top edge.
    pub island_place: IslandPlace,
    /// A free spot along the top edge as a fraction of the screen width, 0
    /// to 1; it wins over [`Settings::island_place`] while it is set.
    pub island_place_free: Option<f64>,
    /// Whether each screen keeps its own place for the virtual island.
    pub island_place_each_screen: bool,
    /// Key of the screen the virtual island is on; `None` is the primary
    /// one. See [`Settings::island_spot`] for the keys.
    pub island_screen: Option<String>,
    /// The place of each screen, by screen key (`"{w}x{h}+{x}+{y}"`). An
    /// entry of a screen that is gone is kept.
    pub island_places: BTreeMap<String, ScreenPlace>,
    /// How the virtual island looks while it rests.
    pub island_shape: IslandShape,
    /// Which screens the notch island shows on (see [`IslandScreens`]).
    pub island_screens: IslandScreens,
    /// How solid the virtual island is while resting, in percent (100 =
    /// solid), from [`GLASS_MIN`] to [`GLASS_MAX`] in steps of [`GLASS_STEP`].
    pub island_glass: u32,
    /// The shimmer the virtual island plays now and then while it rests.
    pub island_shimmer: ShimmerStyle,
    /// How often the shimmer plays.
    pub island_shimmer_every: ShimmerEvery,
    /// Whether the shimmer plays only while the Pocket holds items.
    pub island_shimmer_needs_items: bool,
    /// Whether the island follows the system's Reduce motion: no shimmer, no
    /// shake, plain fades.
    pub island_reduce_motion: bool,
    /// Whether the island on a notch shows jobs and their results in its wings.
    /// Off, it behaves as it always did and notices go to classic toasts. The
    /// virtual island ignores this.
    pub island_jobs: bool,
    /// Whether the one-time hint about the virtual island has been shown (or
    /// was never needed: a new install starts on it).
    pub island_hint_shown: bool,
    /// Whether the island lists the screenshots taken in the last week.
    pub screenshots: bool,
    /// Whether a card with the picture shows when a screenshot is saved.
    pub screenshot_card: bool,
    /// Seconds the screenshot card stays after the pointer leaves it, within
    /// [`CARD_SECS_MIN`]..=[`CARD_SECS_MAX`].
    pub screenshot_card_secs: u32,
    /// Global shortcut that shows the island on the Clipboard history, in the
    /// same form as [`Settings::pocket_shortcut`].
    pub clipboard_shortcut: String,
    /// Global shortcut that starts Copy from screen, in the same form as
    /// [`Settings::pocket_shortcut`].
    pub screen_text_shortcut: String,
    /// Whether Keep Awake lets the screen dim, blank and lock as usual,
    /// keeping only the system awake.
    pub keep_awake_screen_off: bool,
    /// The timed chips of the Quick panel's Keep Awake card, in minutes:
    /// shortest first, unique, at most [`awake::MAX_TIMES`], each within
    /// [`awake::MIN_TIME`] and [`awake::MAX_TIME`].
    pub keep_awake_times: Vec<u32>,
    /// What a click on the Keep Awake tile (or the menu's Start Keep Awake)
    /// starts: one of `keep_awake_times`, in minutes, or 0 for until
    /// stopped. A time not among them reads as 0.
    pub keep_awake_start: u32,
    /// Folders pinned to the move ring, in order (unique, at most
    /// [`MAX_PINNED`]).
    pub pinned_folders: Vec<PathBuf>,
    /// How long the pointer must rest on Move or Copy to before its ring
    /// opens, in milliseconds (200 to 1000, in steps of 100).
    pub move_hold_ms: u32,
    /// Actions the user turned off. They keep their place in the settings
    /// list but are not on the wheel; an action is never in both this and
    /// `actions`.
    pub hidden_actions: Vec<ActionId>,
    /// Every action in the settings list's order, shown or not, so turning
    /// one on or off never moves it. Ignored when its shown actions are not
    /// in `actions`' order (a hand-edited file); empty in older files.
    pub action_order: Vec<ActionId>,
    /// The Settings window's pages whose How to card the user closed, by
    /// key (`"general"`, `"pocket"`, ...; unique). A page's card is open
    /// until then.
    pub closed_how_to: Vec<String>,
    /// The PDF window's To images format: `"png"` or `"jpeg"`. Any other
    /// value reads as `"png"`.
    pub pdf_image_format: String,
    /// The PDF window's To images resolution in DPI: 300 (Print) or 150
    /// (Screen). Any other value reads as 300.
    pub pdf_image_dpi: u32,
    /// Whether the Welcome setup was finished, skipped or closed. Vento
    /// writes `false` only on a fresh install and opens the setup while it
    /// is `false`; a file without the key means `true`.
    pub welcome_done: bool,
    /// Whether Vento looks for a new version on GitHub once a day (macOS).
    /// `false` stops the daily check; Check now in About still works. A
    /// file without the key means `true`.
    pub check_for_updates: bool,
    /// The rules and list order the Rename window last used; it opens on
    /// them. Saved in the `[rename]` table.
    pub rename: RenameMemory,
    /// What the Markup window remembers; see [`MarkupPrefs`].
    pub markup: MarkupPrefs,
}

/// The most folders that can be pinned to the move ring.
pub const MAX_PINNED: usize = 7;

/// Default and bounds of [`Settings::move_hold_ms`], and the step it moves
/// in.
const DEFAULT_MOVE_HOLD_MS: u32 = 400;
pub const MIN_MOVE_HOLD_MS: u32 = 200;
pub const MAX_MOVE_HOLD_MS: u32 = 1000;
pub const MOVE_HOLD_STEP_MS: u32 = 100;

/// Default and bounds of [`Settings::screenshot_card_secs`].
const DEFAULT_CARD_SECS: u32 = 4;
pub const CARD_SECS_MIN: u32 = 2;
pub const CARD_SECS_MAX: u32 = 8;

fn default_pocket_shortcut() -> String {
    "ctrl+alt+p".to_owned()
}

fn default_clipboard_shortcut() -> String {
    "ctrl+alt+v".to_owned()
}

/// Copy from screen's shortcut: ⌃⌥T on a Mac; elsewhere Ctrl+Alt+O (for
/// OCR), as GNOME opens a terminal on Ctrl+Alt+T.
fn default_screen_text_shortcut() -> String {
    if cfg!(target_os = "macos") {
        "ctrl+alt+t".to_owned()
    } else {
        "ctrl+alt+o".to_owned()
    }
}

fn default_actions() -> Vec<ActionId> {
    vec![
        ActionId::Pocket,
        ActionId::Copy,
        ActionId::Move,
        ActionId::CopyPath,
        ActionId::Terminal,
    ]
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            layout: Layout::Honeycomb,
            trigger: Modifier::Ctrl,
            shake_to_open: true,
            actions: default_actions(),
            copy_path_format: PathFormat::Plain,
            appearance: Appearance::System,
            theme: ThemeName::Vento,
            terminal: None,
            pocket_remove_after_drop: false,
            pocket_keep_copies: false,
            pocket_view: PocketView::Kinds,
            language: "en".to_owned(),
            pocket_shortcut: default_pocket_shortcut(),
            clipboard_history: true,
            island_mode: IslandMode::Classic,
            island_place: IslandPlace::Centre,
            island_place_free: None,
            island_place_each_screen: true,
            island_screen: None,
            island_places: BTreeMap::new(),
            island_shape: IslandShape::Island,
            island_screens: IslandScreens::Notch,
            island_glass: GLASS_DEFAULT,
            island_shimmer: ShimmerStyle::Sweep,
            island_shimmer_every: ShimmerEvery::Sometimes,
            island_shimmer_needs_items: true,
            island_reduce_motion: true,
            island_jobs: true,
            island_hint_shown: false,
            screenshots: false,
            screenshot_card: true,
            screenshot_card_secs: DEFAULT_CARD_SECS,
            clipboard_shortcut: default_clipboard_shortcut(),
            screen_text_shortcut: default_screen_text_shortcut(),
            keep_awake_screen_off: false,
            keep_awake_times: awake::DEFAULT_TIMES.to_vec(),
            keep_awake_start: 0,
            pinned_folders: Vec::new(),
            move_hold_ms: DEFAULT_MOVE_HOLD_MS,
            hidden_actions: Vec::new(),
            action_order: Vec::new(),
            closed_how_to: Vec::new(),
            pdf_image_format: "png".to_owned(),
            pdf_image_dpi: 300,
            welcome_done: true,
            check_for_updates: true,
            rename: RenameMemory::default(),
            markup: MarkupPrefs::default(),
        }
    }
}

/// On-disk shape: actions are plain strings so unknown future keys don't
/// fail the whole file. Missing fields keep their defaults.
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct RawSettings {
    layout: Layout,
    trigger: Modifier,
    shake_to_open: bool,
    actions: Vec<String>,
    copy_path_format: PathFormat,
    appearance: Appearance,
    theme: ThemeName,
    terminal: Option<String>,
    pocket_remove_after_drop: bool,
    pocket_keep_copies: bool,
    pocket_view: PocketView,
    language: String,
    pocket_shortcut: String,
    clipboard_history: bool,
    /// `None` is a file written before the virtual island existed, which
    /// keeps the classic one; a new install gets the virtual one from the
    /// Welcome setup, which writes the key.
    island_mode: Option<IslandMode>,
    island_place: IslandPlace,
    #[serde(deserialize_with = "lenient_free")]
    island_place_free: Option<f64>,
    island_place_each_screen: bool,
    island_screen: Option<String>,
    #[serde(deserialize_with = "lenient_places")]
    island_places: BTreeMap<String, ScreenPlace>,
    #[serde(deserialize_with = "lenient_shape")]
    island_shape: IslandShape,
    #[serde(deserialize_with = "lenient_screens")]
    island_screens: IslandScreens,
    island_glass: u32,
    #[serde(deserialize_with = "lenient_shimmer")]
    island_shimmer: ShimmerStyle,
    #[serde(deserialize_with = "lenient_shimmer_every")]
    island_shimmer_every: ShimmerEvery,
    island_shimmer_needs_items: bool,
    island_reduce_motion: bool,
    island_jobs: bool,
    island_hint_shown: bool,
    screenshots: bool,
    screenshot_card: bool,
    screenshot_card_secs: u32,
    clipboard_shortcut: String,
    screen_text_shortcut: String,
    keep_awake_screen_off: bool,
    keep_awake_times: Vec<u32>,
    keep_awake_start: u32,
    pinned_folders: Vec<PathBuf>,
    move_hold_ms: u32,
    hidden_actions: Vec<String>,
    action_order: Vec<String>,
    closed_how_to: Vec<String>,
    pdf_image_format: String,
    pdf_image_dpi: u32,
    welcome_done: bool,
    check_for_updates: bool,
    /// The Markup window's remembered choices, flat; see [`MarkupPrefs`].
    markup_tool: toml::Value,
    markup_brush: toml::Value,
    markup_color: toml::Value,
    markup_opacity: toml::Value,
    markup_width: toml::Value,
    markup_recent: toml::Value,
    markup_bg_preset: toml::Value,
    markup_bg_padding: toml::Value,
    markup_bg_corners: toml::Value,
    markup_bg_shadow: toml::Value,
    markup_bg_aspect: toml::Value,
    rename: RawRename,
}

/// The `[rename]` table. Rules stay raw values so one bad entry is dropped
/// alone and the order is a plain string that reads leniently.
#[derive(Serialize)]
struct RawRename {
    last_rules: Vec<toml::Value>,
    order: String,
    reverse: bool,
}

impl Default for RawRename {
    fn default() -> Self {
        RawRename::from(&RenameMemory::default())
    }
}

/// Reads the table field by field: a wrong-typed field falls back to its
/// default and a non-table value is an empty table, so a hand-edit here never
/// fails the whole settings file.
impl<'de> Deserialize<'de> for RawRename {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut raw = RawRename::default();
        let toml::Value::Table(table) = toml::Value::deserialize(d)? else {
            warn!("ignoring a [rename] that is not a table");
            return Ok(raw);
        };
        match table.get("last_rules") {
            Some(toml::Value::Array(rules)) => raw.last_rules = rules.clone(),
            Some(_) => warn!("ignoring rename.last_rules: not a list"),
            None => {}
        }
        match table.get("order") {
            Some(toml::Value::String(order)) => raw.order = order.clone(),
            Some(_) => warn!("ignoring rename.order: not a string"),
            None => {}
        }
        match table.get("reverse") {
            Some(toml::Value::Boolean(reverse)) => raw.reverse = *reverse,
            Some(_) => warn!("ignoring rename.reverse: not true or false"),
            None => {}
        }
        Ok(raw)
    }
}

impl From<&RenameMemory> for RawRename {
    fn from(m: &RenameMemory) -> Self {
        RawRename {
            last_rules: m
                .rules
                .iter()
                .filter_map(|r| {
                    toml::Value::try_from(r)
                        .inspect_err(|e| warn!("not saving a rename rule: {e}"))
                        .ok()
                })
                .collect(),
            order: match m.order.by {
                OrderBy::Name => "name",
                OrderBy::Modified => "modified",
                OrderBy::Size => "size",
            }
            .to_owned(),
            reverse: m.order.reverse,
        }
    }
}

impl From<RawRename> for RenameMemory {
    fn from(raw: RawRename) -> Self {
        let rules = raw
            .last_rules
            .into_iter()
            .filter_map(|v| match v.try_into::<Rule>() {
                Ok(Rule::Number {
                    after,
                    start,
                    digits,
                    separator,
                }) => Some(Rule::Number {
                    after,
                    start,
                    digits: digits.clamp(1, 6),
                    separator,
                }),
                Ok(rule) => Some(rule),
                Err(e) => {
                    warn!("ignoring a bad rename rule: {e}");
                    None
                }
            })
            .collect();
        let by = match raw.order.as_str() {
            "modified" => OrderBy::Modified,
            "size" => OrderBy::Size,
            _ => OrderBy::Name,
        };
        RenameMemory {
            rules,
            order: Order {
                by,
                reverse: raw.reverse,
            },
        }
    }
}

impl Default for RawSettings {
    fn default() -> Self {
        let mut raw = RawSettings::from(&Settings::default());
        // A file without the key keeps the classic island.
        raw.island_mode = None;
        raw
    }
}

impl From<&Settings> for RawSettings {
    fn from(s: &Settings) -> Self {
        let markup = RawMarkup::from(&s.markup);
        RawSettings {
            layout: s.layout,
            trigger: s.trigger,
            shake_to_open: s.shake_to_open,
            actions: s.actions.iter().map(|a| a.key().to_owned()).collect(),
            copy_path_format: s.copy_path_format,
            appearance: s.appearance,
            theme: s.theme,
            terminal: s.terminal.clone(),
            pocket_remove_after_drop: s.pocket_remove_after_drop,
            pocket_keep_copies: s.pocket_keep_copies,
            pocket_view: s.pocket_view,
            language: s.language.clone(),
            pocket_shortcut: s.pocket_shortcut.clone(),
            clipboard_history: s.clipboard_history,
            island_mode: Some(s.island_mode),
            island_place: s.island_place,
            island_place_free: s.island_place_free,
            island_place_each_screen: s.island_place_each_screen,
            island_screen: s.island_screen.clone(),
            island_places: s.island_places.clone(),
            island_shape: s.island_shape,
            island_screens: s.island_screens,
            island_glass: s.island_glass,
            island_shimmer: s.island_shimmer,
            island_shimmer_every: s.island_shimmer_every,
            island_shimmer_needs_items: s.island_shimmer_needs_items,
            island_reduce_motion: s.island_reduce_motion,
            island_jobs: s.island_jobs,
            island_hint_shown: s.island_hint_shown,
            screenshots: s.screenshots,
            screenshot_card: s.screenshot_card,
            screenshot_card_secs: s.screenshot_card_secs,
            clipboard_shortcut: s.clipboard_shortcut.clone(),
            screen_text_shortcut: s.screen_text_shortcut.clone(),
            keep_awake_screen_off: s.keep_awake_screen_off,
            keep_awake_times: s.keep_awake_times.clone(),
            keep_awake_start: s.keep_awake_start,
            pinned_folders: s.pinned_folders.clone(),
            move_hold_ms: s.move_hold_ms,
            hidden_actions: s
                .hidden_actions
                .iter()
                .map(|a| a.key().to_owned())
                .collect(),
            action_order: s.action_order.iter().map(|a| a.key().to_owned()).collect(),
            closed_how_to: s.closed_how_to.clone(),
            pdf_image_format: s.pdf_image_format.clone(),
            pdf_image_dpi: s.pdf_image_dpi,
            welcome_done: s.welcome_done,
            check_for_updates: s.check_for_updates,
            markup_tool: markup.tool,
            markup_brush: markup.brush,
            markup_color: markup.color,
            markup_opacity: markup.opacity,
            markup_width: markup.width,
            markup_recent: markup.recent,
            markup_bg_preset: markup.bg_preset,
            markup_bg_padding: markup.bg_padding,
            markup_bg_corners: markup.bg_corners,
            markup_bg_shadow: markup.bg_shadow,
            markup_bg_aspect: markup.bg_aspect,
            rename: RawRename::from(&s.rename),
        }
    }
}

impl From<RawSettings> for Settings {
    fn from(raw: RawSettings) -> Self {
        let mut actions: Vec<ActionId> = Vec::new();
        for id in raw
            .actions
            .iter()
            .filter_map(|k| ActionId::from_key(k))
            .filter(|a| a.available())
        {
            if !actions.contains(&id) {
                actions.push(id);
            }
        }
        actions.truncate(MAX_ACTIONS);
        if actions.is_empty() {
            actions = default_actions();
        }
        // An action listed as both shown and hidden counts as shown.
        let mut hidden_actions: Vec<ActionId> = Vec::new();
        for id in raw
            .hidden_actions
            .iter()
            .filter_map(|k| ActionId::from_key(k))
            .filter(|a| a.available())
        {
            if !actions.contains(&id) && !hidden_actions.contains(&id) {
                hidden_actions.push(id);
            }
        }
        let home = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf());
        let mut action_order: Vec<ActionId> = Vec::new();
        for id in raw
            .action_order
            .iter()
            .filter_map(|k| ActionId::from_key(k))
            .filter(|a| a.available())
        {
            if !action_order.contains(&id) {
                action_order.push(id);
            }
        }
        let mut pinned_folders: Vec<PathBuf> = Vec::new();
        for folder in raw.pinned_folders {
            let folder = expand_home(folder, home.as_deref());
            if !pinned_folders.contains(&folder) {
                pinned_folders.push(folder);
            }
        }
        pinned_folders.truncate(MAX_PINNED);
        let mut closed_how_to: Vec<String> = Vec::new();
        for page in raw.closed_how_to {
            if !closed_how_to.contains(&page) {
                closed_how_to.push(page);
            }
        }
        // Round to the nearest 100 (halves up), then keep within bounds.
        let keep_awake_times = awake::tidy_times(&raw.keep_awake_times);
        let keep_awake_start = if keep_awake_times.contains(&raw.keep_awake_start) {
            raw.keep_awake_start
        } else {
            0
        };
        let move_hold_ms = (raw.move_hold_ms.saturating_add(50) / 100 * 100)
            .clamp(MIN_MOVE_HOLD_MS, MAX_MOVE_HOLD_MS);
        let screenshot_card_secs = raw.screenshot_card_secs.clamp(CARD_SECS_MIN, CARD_SECS_MAX);
        Settings {
            layout: raw.layout,
            trigger: raw.trigger,
            shake_to_open: raw.shake_to_open,
            actions,
            copy_path_format: raw.copy_path_format,
            appearance: raw.appearance,
            theme: raw.theme,
            terminal: raw.terminal,
            pocket_remove_after_drop: raw.pocket_remove_after_drop,
            pocket_keep_copies: raw.pocket_keep_copies,
            pocket_view: raw.pocket_view,
            language: raw.language,
            pocket_shortcut: raw.pocket_shortcut,
            clipboard_history: raw.clipboard_history,
            island_mode: raw.island_mode.unwrap_or(IslandMode::Classic),
            island_place: raw.island_place,
            island_place_free: raw.island_place_free,
            island_place_each_screen: raw.island_place_each_screen,
            island_screen: raw.island_screen,
            island_places: raw.island_places,
            island_shape: raw.island_shape,
            island_screens: raw.island_screens,
            island_glass: clamp_glass(raw.island_glass),
            island_shimmer: raw.island_shimmer,
            island_shimmer_every: raw.island_shimmer_every,
            island_shimmer_needs_items: raw.island_shimmer_needs_items,
            island_reduce_motion: raw.island_reduce_motion,
            island_jobs: raw.island_jobs,
            island_hint_shown: raw.island_hint_shown,
            screenshots: raw.screenshots,
            screenshot_card: raw.screenshot_card,
            screenshot_card_secs,
            clipboard_shortcut: raw.clipboard_shortcut,
            screen_text_shortcut: raw.screen_text_shortcut,
            keep_awake_screen_off: raw.keep_awake_screen_off,
            keep_awake_times,
            keep_awake_start,
            pinned_folders,
            move_hold_ms,
            hidden_actions,
            action_order,
            closed_how_to,
            pdf_image_format: if raw.pdf_image_format == "jpeg" {
                raw.pdf_image_format
            } else {
                "png".to_owned()
            },
            pdf_image_dpi: if raw.pdf_image_dpi == 150 { 150 } else { 300 },
            welcome_done: raw.welcome_done,
            check_for_updates: raw.check_for_updates,
            rename: raw.rename.into(),
            markup: MarkupPrefs::from(RawMarkup {
                tool: raw.markup_tool,
                brush: raw.markup_brush,
                color: raw.markup_color,
                opacity: raw.markup_opacity,
                width: raw.markup_width,
                recent: raw.markup_recent,
                bg_preset: raw.markup_bg_preset,
                bg_padding: raw.markup_bg_padding,
                bg_corners: raw.markup_bg_corners,
                bg_shadow: raw.markup_bg_shadow,
                bg_aspect: raw.markup_bg_aspect,
            }),
        }
    }
}

/// `path` with a leading `~` (alone or followed by `/`) replaced by `home`,
/// as in a hand-written settings file. Other paths, and every path when
/// `home` is unknown, come back as they are.
fn expand_home(path: PathBuf, home: Option<&Path>) -> PathBuf {
    match (home, path.strip_prefix("~")) {
        (Some(home), Ok(rest)) => home.join(rest),
        _ => path,
    }
}

/// Why a settings file could not be loaded.
#[derive(thiserror::Error, Debug)]
pub enum SettingsError {
    /// The file exists but could not be read.
    #[error("cannot read the file: {0}")]
    Read(#[from] std::io::Error),
    /// The file is not valid settings TOML. `message` is one line.
    #[error("{}{message}", line.map_or_else(String::new, |l| format!("line {l}: ")))]
    Parse {
        /// 1-based line of the error, when known.
        line: Option<usize>,
        /// What is wrong, without the source excerpt.
        message: String,
    },
}

/// Whether the one-time hint about the virtual island is due: for someone on
/// the classic island, where the virtual one is `offered`, who has not been
/// told yet. A new install starts on the virtual island and is never told
/// (see `welcome::first_settings`). Nothing is said while the settings file
/// could not be `loaded`: the defaults in memory would be saved over it.
pub fn should_show_island_hint(settings: &Settings, offered: bool, loaded: bool) -> bool {
    loaded && offered && settings.island_mode == IslandMode::Classic && !settings.island_hint_shown
}

impl Settings {
    /// Where the virtual island sits on `screen` (its key, the frame as
    /// `"{w}x{h}+{x}+{y}"` rounded to whole pixels): the place saved for that
    /// screen when each screen has its own and this one has an entry, else the
    /// global place.
    pub fn island_spot(&self, screen: Option<&str>) -> IslandSpot {
        let entry = screen
            .filter(|_| self.island_place_each_screen)
            .and_then(|key| self.island_places.get(key));
        if let Some(entry) = entry {
            return IslandSpot::from_parts(entry.place, entry.free);
        }
        IslandSpot::from_parts(self.island_place, self.island_place_free)
    }

    /// Saves where the virtual island sits on `screen`: in that screen's
    /// entry when each screen has its own place and a key is given, else in
    /// the global place.
    pub fn set_island_spot(&mut self, screen: Option<&str>, spot: IslandSpot) {
        let (place, free) = spot.parts();
        match screen {
            Some(key) if self.island_place_each_screen => {
                self.island_places
                    .insert(key.to_owned(), ScreenPlace { place, free });
            }
            _ => {
                self.island_place = place;
                self.island_place_free = free;
            }
        }
    }

    /// Loads settings from `path`: a missing file yields the defaults, an
    /// unreadable or invalid one an error.
    pub fn try_load(path: &Path) -> Result<Settings, SettingsError> {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Settings::default());
            }
            Err(e) => return Err(SettingsError::Read(e)),
        };
        toml::from_str::<RawSettings>(&text)
            .map(Settings::from)
            .map_err(|e| SettingsError::Parse {
                line: e
                    .span()
                    .and_then(|span| text.get(..span.start))
                    .map(|before| before.matches('\n').count() + 1),
                message: e.message().trim().replace('\n', " "),
            })
    }

    /// Loads settings from `path`. Never fails: a missing or invalid file
    /// yields the defaults (invalid files are logged).
    pub fn load(path: &Path) -> Settings {
        Settings::try_load(path).unwrap_or_else(|e| {
            warn!("invalid settings {}: {e}", path.display());
            Settings::default()
        })
    }

    /// Writes settings to `path`, creating the parent folder if needed. The
    /// text goes to `<name>.tmp` beside the file first, is flushed to disk
    /// and renamed into place, so a crash never leaves a half-written file.
    /// When `path` is a symlink, the file it points to is the one replaced,
    /// so the link stays.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(&RawSettings::from(self))
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        // Missing (or a dangling link): write `path` itself.
        let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut tmp = target.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        let written = (|| {
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(text.as_bytes())?;
            durable::sync(&file)?;
            std::fs::rename(&tmp, &target)
        })();
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        written
    }

    /// Every action with whether it is shown on the wheel, each exactly once:
    /// in `action_order` when that agrees with the wheel order, otherwise
    /// the shown ones in wheel order then the hidden ones; any action in
    /// neither list (for example one added by a newer version) comes last.
    pub fn action_rows(&self) -> Vec<(ActionId, bool)> {
        let shown_in_order = self
            .action_order
            .iter()
            .filter(|a| self.actions.contains(a))
            .eq(&self.actions);
        let mut rows: Vec<(ActionId, bool)> = if shown_in_order {
            self.action_order
                .iter()
                .map(|a| (*a, self.actions.contains(a)))
                .collect()
        } else {
            self.actions.iter().map(|a| (*a, true)).collect()
        };
        let offered = ActionId::ALL.iter().filter(|a| a.available());
        for id in self.hidden_actions.iter().chain(offered) {
            if !rows.iter().any(|(a, _)| a == id) {
                rows.push((*id, false));
            }
        }
        rows
    }

    /// Stores `rows` (as returned by [`Settings::action_rows`], possibly
    /// reordered or toggled): the shown rows become `actions`, the others
    /// `hidden_actions`, and the rows' order is kept as `action_order`.
    /// Returns `false` and changes nothing when no row is
    /// shown or more than [`MAX_ACTIONS`] are.
    pub fn set_action_rows(&mut self, rows: &[(ActionId, bool)]) -> bool {
        let shown: Vec<ActionId> = rows.iter().filter(|(_, on)| *on).map(|(a, _)| *a).collect();
        if shown.is_empty() || shown.len() > MAX_ACTIONS {
            return false;
        }
        self.hidden_actions = rows
            .iter()
            .filter(|(_, on)| !*on)
            .map(|(a, _)| *a)
            .collect();
        self.actions = shown;
        self.action_order = rows.iter().map(|(a, _)| *a).collect();
        true
    }
}

/// Moves the item at `from` so it ends up at `to` (clamped to the last
/// index), shifting the ones in between. Does nothing when `from` is out of
/// range.
pub fn move_row<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from >= v.len() {
        return;
    }
    let to = to.min(v.len() - 1);
    let item = v.remove(from);
    v.insert(to, item);
}

/// Parses a shortcut such as `"ctrl+alt+p"` into its modifiers and key.
///
/// Lower-case, `+`-separated: one or more of `ctrl|alt|shift|meta` (`cmd` is
/// an alias of `meta`) in any order, then exactly one ASCII letter or digit.
/// At least one modifier is required, since a bare key would hijack typing.
/// The key is returned lower-case. `None` for anything else.
pub fn parse_shortcut(s: &str) -> Option<(Modifiers, char)> {
    let mut parts: Vec<&str> = s.split('+').collect();
    let key = parts.pop()?;
    let mut chars = key.chars();
    let (Some(key), None) = (chars.next(), chars.next()) else {
        return None;
    };
    if !key.is_ascii_alphanumeric() {
        return None;
    }
    let mut modifiers = Modifiers::default();
    for part in &parts {
        match *part {
            "ctrl" => modifiers.ctrl = true,
            "alt" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "meta" | "cmd" => modifiers.meta = true,
            _ => return None,
        }
    }
    if parts.is_empty() {
        return None;
    }
    Some((modifiers, key.to_ascii_lowercase()))
}

/// Why a shortcut could not be registered.
#[derive(thiserror::Error, Debug, Clone, PartialEq, Eq)]
pub enum ShortcutError {
    /// The spec is not a shortcut. Worded when shown, in the interface
    /// language.
    #[error("{}", invalid_shortcut(.0))]
    Invalid(String),
    /// The system refused the key, in its own (English) words.
    #[error("{0}")]
    Refused(String),
}

/// `invalid shortcut "spec"`, in the interface language.
fn invalid_shortcut(spec: &str) -> String {
    crate::i18n::fill(
        &crate::i18n::tr("invalid shortcut \"{spec}\""),
        &[("spec", spec)],
    )
}

/// Whether macOS keeps `spec` for itself: Cmd alone (quit, hide, copy and
/// the like), Cmd+Shift+3/4/5 (screenshots), or Shift alone (typing a capital
/// letter). A spec that does not parse is not reserved; it is simply invalid.
pub fn is_reserved_shortcut(spec: &str) -> bool {
    let Some((m, key)) = parse_shortcut(spec) else {
        return false;
    };
    let only = |ctrl, alt, shift, meta| {
        m == Modifiers {
            ctrl,
            alt,
            shift,
            meta,
        }
    };
    only(false, false, false, true)
        || only(false, false, true, false)
        || (only(false, false, true, true) && matches!(key, '3' | '4' | '5'))
}

/// How macOS writes the shortcut `spec`: its modifiers as symbols in the
/// order ⌃⌥⇧⌘, then the key upper-cased (`"ctrl+alt+p"` → `"⌃⌥P"`). `None`
/// when it does not parse.
pub fn shortcut_symbols(spec: &str) -> Option<String> {
    let (m, key) = parse_shortcut(spec)?;
    let mut text = String::new();
    for (held, symbol) in [(m.ctrl, '⌃'), (m.alt, '⌥'), (m.shift, '⇧'), (m.meta, '⌘')] {
        if held {
            text.push(symbol);
        }
    }
    text.push(key.to_ascii_uppercase());
    Some(text)
}

/// How GNOME writes the shortcut `spec`: its modifiers as words in GTK's
/// order Shift, Ctrl, Alt, Super, then the key upper-cased, all joined by
/// `+` (`"ctrl+alt+p"` → `"Ctrl+Alt+P"`). `None` when it does not parse.
pub fn shortcut_label(spec: &str) -> Option<String> {
    let (m, key) = parse_shortcut(spec)?;
    let mut text = String::new();
    for (held, word) in [
        (m.shift, "Shift+"),
        (m.ctrl, "Ctrl+"),
        (m.alt, "Alt+"),
        (m.meta, "Super+"),
    ] {
        if held {
            text.push_str(word);
        }
    }
    text.push(key.to_ascii_uppercase());
    Some(text)
}

/// Location of the settings file.
pub fn settings_path() -> PathBuf {
    match ProjectDirs::from("", "", "vento") {
        Some(dirs) => dirs.config_dir().join("settings.toml"),
        None => PathBuf::from("settings.toml"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invalid_shortcut_is_worded_when_it_is_shown() {
        use crate::i18n::with_language;
        let error = ShortcutError::Invalid("p".into());
        assert_eq!(error.to_string(), "invalid shortcut \"p\"");
        with_language("ar", || {
            assert_eq!(error.to_string(), "اختصار غير صالح \"p\"");
        });
        // Made while the language was Arabic, read in English for a log line.
        assert_eq!(
            with_language("en", || error.to_string()),
            "invalid shortcut \"p\""
        );
        // The system's own words are shown as they are.
        let refused = ShortcutError::Refused("in use".into());
        assert_eq!(with_language("ar", || refused.to_string()), "in use");
    }

    /// Settings read from `text`, as a settings file would be.
    fn parse(text: &str) -> Settings {
        Settings::from(toml::from_str::<RawSettings>(text).unwrap())
    }

    #[test]
    fn image_settings_default_and_clamp() {
        let s = parse("pdf_image_dpi = 600");
        assert_eq!(s.pdf_image_dpi, 300);
        assert_eq!(Settings::default().pdf_image_format, "png");
    }

    #[test]
    fn image_settings_keep_the_two_choices_and_nothing_else() {
        let s = parse("pdf_image_format = \"jpeg\"\npdf_image_dpi = 150");
        assert_eq!(s.pdf_image_format, "jpeg");
        assert_eq!(s.pdf_image_dpi, 150);
        let s = parse("pdf_image_format = \"tiff\"\npdf_image_dpi = 0");
        assert_eq!(s.pdf_image_format, "png");
        assert_eq!(s.pdf_image_dpi, 300);
        let s = parse("");
        assert_eq!((s.pdf_image_format.as_str(), s.pdf_image_dpi), ("png", 300));
    }

    #[test]
    fn image_settings_survive_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            pdf_image_format: "jpeg".into(),
            pdf_image_dpi: 150,
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::try_load(&p).unwrap(), s);
    }

    #[test]
    fn rename_memory_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            rename: RenameMemory {
                rules: vec![
                    Rule::Add {
                        text: "x".into(),
                        after: false,
                    },
                    Rule::new_number(),
                ],
                order: Order {
                    by: OrderBy::Size,
                    reverse: true,
                },
            },
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::try_load(&p).unwrap(), s);
    }

    #[test]
    fn rename_memory_drops_bad_rules() {
        let s = parse(
            "[rename]\norder = \"colour\"\nlast_rules = [{ kind = \"add\", text = \"x\", after = true }, { kind = \"nope\" }, { kind = \"number\", after = true, start = 1, digits = 40, separator = \"-\" }]",
        );
        assert_eq!(s.rename.order, Order::default());
        assert_eq!(s.rename.rules.len(), 2);
        assert!(matches!(s.rename.rules[1], Rule::Number { digits: 6, .. }));
        let s = parse(
            "[rename]\nlast_rules = [{ kind = \"number\", after = true, start = 1, digits = 0, separator = \"\" }]",
        );
        assert!(matches!(s.rename.rules[0], Rule::Number { digits: 1, .. }));
    }

    #[test]
    fn wrong_typed_rename_fields_keep_the_rest_of_the_file() {
        let s =
            parse("pdf_image_dpi = 150\n[rename]\nlast_rules = \"x\"\norder = 5\nreverse = \"x\"");
        assert_eq!(s.rename, RenameMemory::default());
        assert_eq!(s.pdf_image_dpi, 150);
        let s = parse("pdf_image_dpi = 150\nrename = \"x\"");
        assert_eq!(s.rename, RenameMemory::default());
        assert_eq!(s.pdf_image_dpi, 150);
    }

    #[test]
    fn rename_is_not_on_the_default_wheel() {
        assert!(!Settings::default().actions.contains(&ActionId::Rename));
        assert_eq!(Settings::default().rename, RenameMemory::default());
    }

    #[test]
    fn markup_off_by_default() {
        let s = Settings::default();
        assert!(!s.actions.contains(&ActionId::Markup));
        assert!(s.action_rows().contains(&(ActionId::Markup, false)));
        let (_dir, p) = write_temp("actions = [\"copy\", \"markup\"]\n");
        assert_eq!(
            Settings::load(&p).actions,
            [ActionId::Copy, ActionId::Markup]
        );
    }

    #[test]
    fn thirteenth_action_refused() {
        let mut s = Settings::default();
        // Whether or not this platform offers all of them, the rule is about
        // the count: twelve shown is full.
        let mut rows: Vec<(ActionId, bool)> = ActionId::ALL
            .iter()
            .map(|a| (*a, *a != ActionId::Markup))
            .collect();
        assert!(s.set_action_rows(&rows), "twelve fit");
        assert_eq!(s.actions.len(), MAX_ACTIONS);
        let before = s.clone();
        rows.last_mut().unwrap().1 = true;
        assert!(!s.set_action_rows(&rows), "a thirteenth is refused");
        assert_eq!(s, before, "a refused change leaves the settings alone");
        // Turning one off first makes room.
        rows[0].1 = false;
        assert!(s.set_action_rows(&rows));
        assert!(s.actions.contains(&ActionId::Markup));
    }

    #[test]
    fn markup_prefs_defaults() {
        let m = Settings::default().markup;
        assert_eq!(m, MarkupPrefs::default());
        assert_eq!(
            (m.tool.as_str(), m.brush.as_str(), m.color.as_str()),
            ("arrow", "pen", "#ff6a1a")
        );
        assert_eq!((m.opacity, m.width), (100, 1));
        assert_eq!(m.recent, ["#ff6a1a", "#e5484d", "#f5c400", "#0a84ff"]);
        assert_eq!(
            (
                m.bg_preset.as_str(),
                m.bg_shadow.as_str(),
                m.bg_aspect.as_str()
            ),
            ("random", "soft", "auto")
        );
        assert_eq!((m.bg_padding, m.bg_corners), (56, 12));
        // A file without any of the keys reads as the defaults.
        assert_eq!(parse("").markup, m);
    }

    #[test]
    fn markup_prefs_clamp() {
        let m = parse("markup_opacity = 0\nmarkup_bg_padding = 500\nmarkup_color = \"red\"").markup;
        assert_eq!(m.opacity, 10);
        assert_eq!(m.bg_padding, 120);
        assert_eq!(m.color, "#ff6a1a");
        let m = parse(
            "markup_opacity = 1000\nmarkup_width = 9\nmarkup_bg_padding = 0\nmarkup_bg_corners = 99",
        )
        .markup;
        assert_eq!(
            (m.opacity, m.width, m.bg_padding, m.bg_corners),
            (100, 2, 16, 32)
        );
        let m = parse("markup_opacity = -5\nmarkup_width = -1\nmarkup_bg_corners = -3").markup;
        assert_eq!((m.opacity, m.width, m.bg_corners), (10, 0, 0));
    }

    #[test]
    fn markup_prefs_unknown_values_fall_back() {
        let m = parse(
            "markup_tool = \"laser\"\nmarkup_brush = \"chalk\"\nmarkup_bg_preset = \"lava\"\n\
             markup_bg_shadow = \"huge\"\nmarkup_bg_aspect = \"3:2\"",
        )
        .markup;
        assert_eq!(m, MarkupPrefs::default());
        let m = parse("markup_tool = \"blur\"\nmarkup_color = \"#ABCDEF\"").markup;
        assert_eq!((m.tool.as_str(), m.color.as_str()), ("blur", "#abcdef"));
    }

    #[test]
    fn wrong_typed_markup_keys_keep_the_rest_of_the_file() {
        let s = parse(
            "pdf_image_dpi = 150\nmarkup_tool = 5\nmarkup_opacity = \"x\"\nmarkup_recent = \"x\"\nmarkup_bg_padding = 3.5",
        );
        assert_eq!(s.markup, MarkupPrefs::default());
        assert_eq!(s.pdf_image_dpi, 150);
    }

    #[test]
    fn markup_recent_keeps_four_valid_colours() {
        let m = parse(
            "markup_recent = [\"#111111\", \"nope\", \"#222222\", \"#333333\", \"#444444\", \"#555555\"]",
        )
        .markup;
        assert_eq!(m.recent, ["#111111", "#222222", "#333333", "#444444"]);
        let m = parse("markup_recent = [\"x\", \"#12\"]").markup;
        assert_eq!(m.recent, MarkupPrefs::default().recent);
        let m = parse("markup_recent = []").markup;
        assert_eq!(m.recent, MarkupPrefs::default().recent);
        let m = parse("markup_recent = [\"#AA0000\"]").markup;
        assert_eq!(m.recent, ["#aa0000"]);
    }

    #[test]
    fn markup_prefs_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            markup: MarkupPrefs {
                tool: "text".into(),
                brush: "neon".into(),
                color: "#0a84ff".into(),
                opacity: 40,
                width: 2,
                recent: vec!["#0a84ff".into(), "#ff6a1a".into()],
                bg_preset: "ocean".into(),
                bg_padding: 80,
                bg_corners: 0,
                bg_shadow: "deep".into(),
                bg_aspect: "16:9".into(),
            },
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::try_load(&p).unwrap(), s);
        let text = std::fs::read_to_string(&p).unwrap();
        assert!(text.contains("markup_tool = \"text\""), "{text}");
        assert!(text.contains("markup_bg_aspect = \"16:9\""), "{text}");
    }

    #[test]
    fn default_settings() {
        let s = Settings::default();
        assert_eq!(s.layout, Layout::Honeycomb);
        assert_eq!(s.trigger, Modifier::Ctrl);
        assert_eq!(
            s.actions,
            [
                ActionId::Pocket,
                ActionId::Copy,
                ActionId::Move,
                ActionId::CopyPath,
                ActionId::Terminal
            ]
        );
        assert_eq!(s.copy_path_format, PathFormat::Plain);
        assert_eq!(s.terminal, None);
    }

    #[test]
    fn default_actions_start_with_pocket() {
        assert_eq!(default_actions()[0], ActionId::Pocket);
        assert_eq!(Settings::default().actions, default_actions());
    }

    #[test]
    fn old_settings_file_without_pocket_keys_loads_with_defaults() {
        // The 1a default file, verbatim.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(
            &p,
            "layout = \"honeycomb\"\ntrigger = \"ctrl\"\n\
             actions = [\"copy\", \"move\", \"copy_path\", \"terminal\"]\n\
             copy_path_format = \"plain\"\n",
        )
        .unwrap();
        let s = Settings::try_load(&p).unwrap();
        assert_eq!(
            s.actions,
            [
                ActionId::Copy,
                ActionId::Move,
                ActionId::CopyPath,
                ActionId::Terminal
            ]
        );
        assert!(!s.pocket_remove_after_drop);
        assert!(!s.pocket_keep_copies);
        assert_eq!(s.pocket_shortcut, "ctrl+alt+p");
    }

    #[test]
    fn pocket_settings_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            pocket_remove_after_drop: true,
            pocket_keep_copies: true,
            pocket_shortcut: "cmd+shift+9".into(),
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn clipboard_defaults() {
        let s = Settings::default();
        assert!(s.clipboard_history);
        assert_eq!(s.clipboard_shortcut, "ctrl+alt+v");
    }

    #[test]
    fn old_file_without_clipboard_keys_loads() {
        // A file from before the Clipboard, with the Pocket keys already set.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(
            &p,
            "layout = \"honeycomb\"\ntrigger = \"ctrl\"\n\
             pocket_shortcut = \"cmd+shift+9\"\n",
        )
        .unwrap();
        let s = Settings::try_load(&p).unwrap();
        assert!(s.clipboard_history);
        assert_eq!(s.clipboard_shortcut, "ctrl+alt+v");
        assert_eq!(s.pocket_shortcut, "cmd+shift+9");
    }

    #[test]
    fn clipboard_keys_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        // Non-default values, so a key lost on save would load back as its
        // default and fail the comparison.
        let s = Settings {
            clipboard_history: false,
            clipboard_shortcut: "cmd+shift+c".into(),
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn screenshot_keys_default() {
        let s = Settings::default();
        assert!(!s.screenshots);
        assert!(s.screenshot_card);
        assert_eq!(s.screenshot_card_secs, 4);
    }

    #[test]
    fn screenshot_keys_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            screenshots: true,
            screenshot_card: false,
            screenshot_card_secs: 6,
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn card_secs_are_clamped() {
        assert_eq!(parse("screenshot_card_secs = 1").screenshot_card_secs, 2);
        assert_eq!(parse("screenshot_card_secs = 30").screenshot_card_secs, 8);
        assert_eq!(parse("screenshot_card_secs = 5").screenshot_card_secs, 5);
    }

    #[test]
    fn keep_awake_keeps_the_screen_on_unless_saved_otherwise() {
        assert!(!Settings::default().keep_awake_screen_off);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            keep_awake_screen_off: true,
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn keep_awake_times_and_start_round_trip() {
        let s = Settings::default();
        assert_eq!(s.keep_awake_times, [15, 30, 60, 120, 240, 480]);
        assert_eq!(s.keep_awake_start, 0);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            keep_awake_times: vec![45, 180],
            keep_awake_start: 180,
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
        // No times at all is kept, not refilled.
        let s = Settings {
            keep_awake_times: Vec::new(),
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn hand_edited_keep_awake_times_are_tidied() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(
            &p,
            "keep_awake_times = [90, 15, 90, 1, 3000]\nkeep_awake_start = 45\n",
        )
        .unwrap();
        let s = Settings::try_load(&p).unwrap();
        assert_eq!(s.keep_awake_times, [15, 90]);
        // 45 is not among the times: until stopped.
        assert_eq!(s.keep_awake_start, 0);
    }

    #[test]
    fn appearance_follows_the_system_unless_saved_otherwise() {
        assert_eq!(Settings::default().appearance, Appearance::System);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            appearance: Appearance::Dark,
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert!(
            std::fs::read_to_string(&p)
                .unwrap()
                .contains("appearance = \"dark\"")
        );
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn the_theme_is_vento_unless_saved_otherwise() {
        assert_eq!(Settings::default().theme, ThemeName::Vento);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            theme: ThemeName::RosePine,
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert!(
            std::fs::read_to_string(&p)
                .unwrap()
                .contains("theme = \"rose_pine\"")
        );
        assert_eq!(Settings::load(&p), s);
        let (_dir, old) = write_temp("trigger = \"ctrl\"\n");
        assert_eq!(Settings::try_load(&old).unwrap().theme, ThemeName::Vento);
    }

    #[test]
    fn the_pocket_opens_on_its_kinds_unless_saved_otherwise() {
        assert_eq!(Settings::default().pocket_view, PocketView::Kinds);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            pocket_view: PocketView::List,
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert!(
            std::fs::read_to_string(&p)
                .unwrap()
                .contains("pocket_view = \"list\"")
        );
        assert_eq!(Settings::load(&p), s);
        // The old layout key is let go: the Pocket opens on its kinds.
        let (_dir, old) = write_temp("pocket_layout = \"stacks\"\n");
        assert_eq!(
            Settings::try_load(&old).unwrap().pocket_view,
            PocketView::Kinds
        );
    }

    #[test]
    fn a_new_install_gets_the_virtual_island() {
        let s = crate::welcome::first_settings(&["en-US".into()]);
        assert_eq!(s.island_mode, IslandMode::Virtual);
        assert_eq!(s.island_place, IslandPlace::Centre);
        assert_eq!(s.island_glass, 55);
    }

    #[test]
    fn the_hint_shows_once_for_existing_users() {
        // A file from before the virtual island: classic, not told yet.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "pocket_view = \"list\"\n").unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert!(!s.island_hint_shown);
        assert!(should_show_island_hint(&s, true, true));
        // Not where the virtual island is not offered.
        assert!(!should_show_island_hint(&s, false, true));
        // Once shown, saved, and read back: never again.
        let told = Settings {
            island_hint_shown: true,
            ..s
        };
        told.save(&path).unwrap();
        let again = Settings::try_load(&path).unwrap();
        assert!(again.island_hint_shown);
        assert!(!should_show_island_hint(&again, true, true));
        // Not while the settings file is broken: it is left alone.
        let (_dir, broken) = write_temp("island_glass = \n");
        let loaded = Settings::try_load(&broken).is_ok();
        assert!(!loaded);
        let defaults = Settings::default();
        assert!(should_show_island_hint(&defaults, true, true));
        assert!(!should_show_island_hint(&defaults, true, loaded));
        // Whoever already chose the virtual island needs no hint.
        let virtual_island = Settings {
            island_mode: IslandMode::Virtual,
            ..Settings::default()
        };
        assert!(!should_show_island_hint(&virtual_island, true, true));
    }

    #[test]
    fn new_installs_never_get_the_hint() {
        let s = crate::welcome::first_settings(&["en-US".into()]);
        assert!(s.island_hint_shown);
        assert!(!should_show_island_hint(&s, true, true));
        // Even if they switch to the classic island later.
        let classic = Settings {
            island_mode: IslandMode::Classic,
            ..s
        };
        assert!(!should_show_island_hint(&classic, true, true));
    }

    #[test]
    fn a_missing_settings_file_keeps_the_classic_island() {
        // v0.1 and v0.2 never wrote the file at startup: no file is an
        // existing user unless the Welcome setup wrote one.
        let dir = tempfile::tempdir().unwrap();
        let s = Settings::try_load(&dir.path().join("nope.toml")).unwrap();
        assert_eq!(s.island_mode, IslandMode::Classic);
        assert_eq!(Settings::default().island_mode, IslandMode::Classic);
    }

    #[test]
    fn center_is_read_as_centre() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "island_place = \"center\"\n").unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert_eq!(s.island_place, IslandPlace::Centre);
        s.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("island_place = \"centre\""), "{text}");
    }

    #[test]
    fn an_existing_file_without_the_key_keeps_the_classic_island() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "pocket_view = \"list\"\n").unwrap();
        assert_eq!(
            Settings::try_load(&path).unwrap().island_mode,
            IslandMode::Classic
        );
    }

    #[test]
    fn island_keys_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let s = Settings {
            island_mode: IslandMode::Virtual,
            island_place: IslandPlace::Right,
            island_glass: 25,
            ..Settings::default()
        };
        s.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("island_mode = \"virtual\""));
        assert!(text.contains("island_place = \"right\""));
        assert!(text.contains("island_glass = 25"));
        assert_eq!(Settings::try_load(&path).unwrap(), s);
    }

    #[test]
    fn island_shape_defaults_to_island() {
        assert_eq!(Settings::default().island_shape, IslandShape::Island);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "island_place = \"left\"\n").unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert_eq!(s.island_shape, IslandShape::Island);
        let first = crate::welcome::first_settings(&["en-US".into()]);
        assert_eq!(first.island_shape, IslandShape::Island);
    }

    #[test]
    fn island_shape_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let s = Settings {
            island_shape: IslandShape::Circle,
            ..Settings::default()
        };
        s.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("island_shape = \"circle\""), "{text}");
        assert_eq!(
            Settings::try_load(&path).unwrap().island_shape,
            IslandShape::Circle
        );
    }

    #[test]
    fn island_shape_garbage_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(
            &path,
            "island_shape = \"hexagon\"\nisland_place = \"left\"\n",
        )
        .unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert_eq!(s.island_shape, IslandShape::Island);
        // The rest of the file is still read.
        assert_eq!(s.island_place, IslandPlace::Left);
    }

    #[test]
    fn island_screens_defaults_to_notch() {
        assert_eq!(Settings::default().island_screens, IslandScreens::Notch);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "island_place = \"left\"\n").unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert_eq!(s.island_screens, IslandScreens::Notch);
        let first = crate::welcome::first_settings(&["en-US".into()]);
        assert_eq!(first.island_screens, IslandScreens::Notch);
    }

    #[test]
    fn island_screens_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let s = Settings {
            island_screens: IslandScreens::All,
            ..Settings::default()
        };
        s.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("island_screens = \"all\""), "{text}");
        assert_eq!(
            Settings::try_load(&path).unwrap().island_screens,
            IslandScreens::All
        );
    }

    #[test]
    fn island_screens_garbage_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(
            &path,
            "island_screens = \"both\"\nisland_place = \"left\"\n",
        )
        .unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert_eq!(s.island_screens, IslandScreens::Notch);
        // The rest of the file is still read.
        assert_eq!(s.island_place, IslandPlace::Left);
    }

    #[test]
    fn spot_parts_round_trip() {
        assert_eq!(
            IslandSpot::from_parts(IslandPlace::Centre, Some(0.25)),
            IslandSpot::Free(250)
        );
        assert_eq!(
            IslandSpot::Free(250).parts(),
            (IslandPlace::Centre, Some(0.25))
        );
        assert_eq!(
            IslandSpot::from_parts(IslandPlace::Right, None),
            IslandSpot::Side(IslandPlace::Right)
        );
        assert_eq!(
            IslandSpot::Side(IslandPlace::Right).parts(),
            (IslandPlace::Right, None)
        );
    }

    #[test]
    fn free_clamped_and_nan() {
        let from = |f| IslandSpot::from_parts(IslandPlace::Left, f);
        assert_eq!(from(Some(1.7)), IslandSpot::Free(1000));
        assert_eq!(from(Some(-0.2)), IslandSpot::Free(0));
        assert_eq!(from(Some(f64::NAN)), IslandSpot::Side(IslandPlace::Left));
    }

    #[test]
    fn spot_for_unknown_screen_is_global() {
        let mut s = Settings {
            island_place: IslandPlace::Right,
            ..Settings::default()
        };
        s.island_places.insert(
            "A".to_owned(),
            ScreenPlace {
                place: IslandPlace::Left,
                free: None,
            },
        );
        assert_eq!(
            s.island_spot(Some("A")),
            IslandSpot::Side(IslandPlace::Left)
        );
        assert_eq!(
            s.island_spot(Some("B")),
            IslandSpot::Side(IslandPlace::Right)
        );
        assert_eq!(s.island_spot(None), IslandSpot::Side(IslandPlace::Right));
    }

    #[test]
    fn set_spot_writes_the_screen_entry() {
        let mut s = Settings::default();
        s.set_island_spot(Some("A"), IslandSpot::Free(300));
        assert_eq!(s.island_spot(Some("A")), IslandSpot::Free(300));
        assert_eq!(s.island_place_free, None);
        s.set_island_spot(None, IslandSpot::Side(IslandPlace::Left));
        assert_eq!(s.island_place, IslandPlace::Left);
        assert_eq!(s.island_places.len(), 1);
    }

    #[test]
    fn each_screen_off_uses_global() {
        let mut s = Settings {
            island_place_each_screen: false,
            ..Settings::default()
        };
        s.set_island_spot(Some("A"), IslandSpot::Free(300));
        assert!(s.island_places.is_empty());
        assert_eq!(s.island_place_free, Some(0.3));
        assert_eq!(s.island_spot(Some("A")), IslandSpot::Free(300));
        assert_eq!(s.island_spot(None), IslandSpot::Free(300));
    }

    #[test]
    fn per_screen_round_trips_through_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let mut s = Settings {
            island_screen: Some("2560x1440+1920+0".to_owned()),
            island_place_free: Some(0.75),
            ..Settings::default()
        };
        s.set_island_spot(Some("1920x1080+0+0"), IslandSpot::Side(IslandPlace::Left));
        s.set_island_spot(Some("2560x1440+1920+0"), IslandSpot::Free(250));
        s.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("1920x1080+0+0"), "{text}");
        let back = Settings::try_load(&path).unwrap();
        assert_eq!(back.island_places, s.island_places);
        assert_eq!(back.island_screen.as_deref(), Some("2560x1440+1920+0"));
        assert_eq!(back.island_place_free, Some(0.75));
        assert!(back.island_place_each_screen);
        assert_eq!(
            back.island_spot(Some("2560x1440+1920+0")),
            IslandSpot::Free(250)
        );
        assert_eq!(back, s);
    }

    #[test]
    fn old_file_loads_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "island_place = \"left\"\n").unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert!(s.island_place_each_screen);
        assert!(s.island_places.is_empty());
        assert_eq!(s.island_place_free, None);
        assert_eq!(s.island_screen, None);
    }

    #[test]
    fn bad_places_are_dropped_quietly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(
            &path,
            "island_place_free = 1.7\n\
             [island_places.\"good\"]\nplace = \"right\"\nfree = 2.0\n\
             [island_places.\"bad place\"]\nplace = \"sideways\"\n\
             [island_places.\"bad type\"]\nplace = 7\n\
             [island_places.\"bad free\"]\nplace = \"left\"\nfree = \"x\"\n",
        )
        .unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert_eq!(s.island_place_free, Some(1.0));
        assert_eq!(s.island_spot(Some("good")), IslandSpot::Free(1000));
        assert_eq!(s.island_spot(Some("bad place")), s.island_spot(None));
        assert_eq!(s.island_spot(Some("bad type")), s.island_spot(None));
        assert_eq!(
            s.island_spot(Some("bad free")),
            IslandSpot::Side(IslandPlace::Left)
        );
        assert_eq!(s.island_places.len(), 2);
    }

    #[test]
    fn an_integer_free_value_is_a_number() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(
            &path,
            "island_place_free = 1\n[island_places.\"A\"]\nplace = \"left\"\nfree = 1\n",
        )
        .unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert_eq!(s.island_place_free, Some(1.0));
        assert_eq!(s.island_spot(None), IslandSpot::Free(1000));
        assert_eq!(s.island_spot(Some("A")), IslandSpot::Free(1000));
    }

    #[test]
    fn free_value_that_is_not_a_number_is_none() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(
            &path,
            "island_place_free = \"left\"\nisland_place = \"left\"\n",
        )
        .unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert_eq!(s.island_place_free, None);
        assert_eq!(s.island_place, IslandPlace::Left);
        std::fs::write(&path, "island_place_free = nan\n").unwrap();
        assert_eq!(Settings::try_load(&path).unwrap().island_place_free, None);
        std::fs::write(&path, "island_places = 5\n").unwrap();
        assert!(Settings::try_load(&path).unwrap().island_places.is_empty());
    }

    #[test]
    fn shimmer_defaults() {
        let d = Settings::default();
        assert_eq!(d.island_shimmer, ShimmerStyle::Sweep);
        assert_eq!(d.island_shimmer_every, ShimmerEvery::Sometimes);
        assert!(d.island_shimmer_needs_items);
        assert!(d.island_reduce_motion);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "island_place = \"left\"\n").unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert_eq!(s.island_shimmer, ShimmerStyle::Sweep);
        assert_eq!(s.island_shimmer_every, ShimmerEvery::Sometimes);
        assert!(s.island_shimmer_needs_items);
        assert!(s.island_reduce_motion);
        let first = crate::welcome::first_settings(&["en-US".into()]);
        assert_eq!(first.island_shimmer, ShimmerStyle::Sweep);
        assert_eq!(first.island_shimmer_every, ShimmerEvery::Sometimes);
        assert!(first.island_shimmer_needs_items);
        assert!(first.island_reduce_motion);
    }

    #[test]
    fn shimmer_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let s = Settings {
            island_shimmer: ShimmerStyle::EdgeRun,
            island_shimmer_every: ShimmerEvery::Often,
            island_shimmer_needs_items: false,
            island_reduce_motion: false,
            ..Settings::default()
        };
        s.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("island_shimmer = \"edge_run\""), "{text}");
        assert!(text.contains("island_shimmer_every = \"often\""), "{text}");
        let back = Settings::try_load(&path).unwrap();
        assert_eq!(back.island_shimmer, ShimmerStyle::EdgeRun);
        assert_eq!(back.island_shimmer_every, ShimmerEvery::Often);
        assert!(!back.island_shimmer_needs_items);
        assert!(!back.island_reduce_motion);
        assert_eq!(back, s);
    }

    #[test]
    fn island_jobs_defaults_on_and_round_trips() {
        assert!(Settings::default().island_jobs);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "island_place = \"left\"\n").unwrap();
        assert!(Settings::try_load(&path).unwrap().island_jobs);
        let s = Settings {
            island_jobs: false,
            ..Settings::default()
        };
        s.save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("island_jobs = false"), "{text}");
        assert!(!Settings::try_load(&path).unwrap().island_jobs);
    }

    #[test]
    fn shimmer_garbage_falls_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(
            &path,
            "island_shimmer = \"disco\"\nisland_shimmer_every = 7\nisland_place = \"left\"\n",
        )
        .unwrap();
        let s = Settings::try_load(&path).unwrap();
        assert_eq!(s.island_shimmer, ShimmerStyle::Sweep);
        assert_eq!(s.island_shimmer_every, ShimmerEvery::Sometimes);
        // The rest of the file is still read.
        assert_eq!(s.island_place, IslandPlace::Left);
    }

    #[test]
    fn shimmer_periods() {
        assert_eq!(ShimmerEvery::Rarely.period(), Duration::from_secs(600));
        assert_eq!(ShimmerEvery::Sometimes.period(), Duration::from_secs(120));
        assert_eq!(ShimmerEvery::Often.period(), Duration::from_secs(30));
    }

    #[test]
    fn glass_is_clamped_and_stepped() {
        assert_eq!(clamp_glass(0), 10);
        assert_eq!(clamp_glass(101), 100);
        assert_eq!(clamp_glass(57), 55);
        assert_eq!(clamp_glass(58), 60);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "island_glass = 3\n").unwrap();
        assert_eq!(Settings::try_load(&path).unwrap().island_glass, 10);
    }

    #[test]
    fn the_language_is_english_unless_saved_otherwise() {
        assert_eq!(Settings::default().language, "en");
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            language: "ar".to_owned(),
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert!(
            std::fs::read_to_string(&p)
                .unwrap()
                .contains("language = \"ar\"")
        );
        assert_eq!(Settings::load(&p), s);
        let (_dir, old) = write_temp("trigger = \"ctrl\"\n");
        assert_eq!(Settings::try_load(&old).unwrap().language, "en");
        // A value Vento does not know loads as it is; `i18n::resolve`
        // treats it as English.
        let (_dir, odd) = write_temp("language = \"xx\"\n");
        assert_eq!(Settings::try_load(&odd).unwrap().language, "xx");
    }

    #[test]
    fn old_file_without_appearance_follows_the_system() {
        let (_dir, p) = write_temp("trigger = \"ctrl\"\n");
        assert_eq!(
            Settings::try_load(&p).unwrap().appearance,
            Appearance::System
        );
    }

    #[test]
    fn a_misspelt_appearance_rejects_the_file_like_any_other_choice() {
        let (_dir, p) = write_temp("appearance = \"sepia\"\n");
        assert!(matches!(
            Settings::try_load(&p),
            Err(SettingsError::Parse { line: Some(1), .. })
        ));
    }

    #[test]
    fn screen_text_defaults() {
        let expected = if cfg!(target_os = "macos") {
            "ctrl+alt+t"
        } else {
            "ctrl+alt+o"
        };
        assert_eq!(Settings::default().screen_text_shortcut, expected);
    }

    #[test]
    fn old_file_without_screen_text_key_loads() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(&p, "trigger = \"ctrl\"\n").unwrap();
        let s = Settings::try_load(&p).unwrap();
        assert_eq!(s.screen_text_shortcut, default_screen_text_shortcut());
    }

    #[test]
    fn screen_text_key_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            screen_text_shortcut: "cmd+shift+e".into(),
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn how_to_cards_start_open_and_closed_ones_round_trip() {
        assert!(Settings::default().closed_how_to.is_empty());
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        // A page listed twice counts once.
        std::fs::write(&p, "closed_how_to = [\"pocket\", \"wheel\", \"pocket\"]\n").unwrap();
        assert_eq!(Settings::load(&p).closed_how_to, ["pocket", "wheel"]);
        let s = Settings {
            closed_how_to: vec!["general".into()],
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn shake_to_open_defaults_on_and_round_trips() {
        assert!(Settings::default().shake_to_open);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        // A file from before the key: on.
        std::fs::write(&p, "trigger = \"ctrl\"\n").unwrap();
        assert!(Settings::try_load(&p).unwrap().shake_to_open);
        let s = Settings {
            shake_to_open: false,
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn parse_shortcut_accepts_ctrl_alt_p_and_cmd_alias() {
        let (m, k) = parse_shortcut("ctrl+alt+p").unwrap();
        assert_eq!(
            m,
            Modifiers {
                ctrl: true,
                alt: true,
                ..Modifiers::default()
            }
        );
        assert_eq!(k, 'p');
        let (m, k) = parse_shortcut("cmd+shift+7").unwrap();
        assert_eq!(
            m,
            Modifiers {
                meta: true,
                shift: true,
                ..Modifiers::default()
            }
        );
        assert_eq!(k, '7');
        assert_eq!(parse_shortcut("meta+x"), parse_shortcut("cmd+x"));
        // Order is free; the key is lower-cased.
        assert_eq!(parse_shortcut("alt+ctrl+P"), parse_shortcut("ctrl+alt+p"));
    }

    #[test]
    fn parse_shortcut_rejects_bad() {
        for bad in ["", "ctrl+", "ctrl+pp", "hyper+p", "ctrl+é", "+p", "ctrl++p"] {
            assert_eq!(parse_shortcut(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn reserved_shortcuts() {
        for reserved in ["cmd+q", "cmd+shift+4", "shift+a", "meta+h", "cmd+shift+3"] {
            assert!(is_reserved_shortcut(reserved), "{reserved:?}");
        }
        for free in ["ctrl+alt+p", "cmd+alt+p", "cmd+shift+a", "ctrl+p", "bogus"] {
            assert!(!is_reserved_shortcut(free), "{free:?}");
        }
    }

    #[test]
    fn parse_shortcut_requires_a_modifier() {
        assert_eq!(parse_shortcut("p"), None);
    }

    #[test]
    fn shortcut_symbols() {
        assert_eq!(
            super::shortcut_symbols("ctrl+alt+p").as_deref(),
            Some("⌃⌥P")
        );
        assert_eq!(
            super::shortcut_symbols("cmd+shift+7").as_deref(),
            Some("⇧⌘7")
        );
        // Always in the macOS order ⌃⌥⇧⌘, whatever order the spec uses.
        assert_eq!(
            super::shortcut_symbols("meta+shift+alt+ctrl+k").as_deref(),
            Some("⌃⌥⇧⌘K")
        );
        assert_eq!(super::shortcut_symbols("ctrl+p+q"), None);
        assert_eq!(super::shortcut_symbols("p"), None);
    }

    #[test]
    fn shortcut_label() {
        assert_eq!(
            super::shortcut_label("ctrl+alt+p").as_deref(),
            Some("Ctrl+Alt+P")
        );
        // Always in GTK's order Shift, Ctrl, Alt, Super.
        assert_eq!(
            super::shortcut_label("meta+alt+ctrl+shift+k").as_deref(),
            Some("Shift+Ctrl+Alt+Super+K")
        );
        assert_eq!(super::shortcut_label("cmd+7").as_deref(), Some("Super+7"));
        assert_eq!(super::shortcut_label("ctrl+p+q"), None);
        assert_eq!(super::shortcut_label("p"), None);
    }

    #[test]
    fn load_missing_returns_default() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            Settings::load(&dir.path().join("nope.toml")),
            Settings::default()
        );
    }

    #[test]
    fn load_invalid_toml_returns_default() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(&p, "layout = [").unwrap();
        assert_eq!(Settings::load(&p), Settings::default());
    }

    #[test]
    fn default_is_done() {
        assert!(Settings::default().welcome_done);
    }

    #[test]
    fn missing_key_means_done() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(&p, "layout = \"petals\"\n").unwrap();
        assert!(Settings::try_load(&p).unwrap().welcome_done);
    }

    #[test]
    fn welcome_done_false_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        Settings {
            welcome_done: false,
            ..Settings::default()
        }
        .save(&p)
        .unwrap();
        assert!(!Settings::try_load(&p).unwrap().welcome_done);
    }

    #[test]
    fn check_for_updates_defaults_on_and_round_trips_off() {
        assert!(Settings::default().check_for_updates);
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(&p, "layout = \"petals\"\n").unwrap();
        assert!(Settings::try_load(&p).unwrap().check_for_updates);
        Settings {
            check_for_updates: false,
            ..Settings::default()
        }
        .save(&p)
        .unwrap();
        assert!(!Settings::try_load(&p).unwrap().check_for_updates);
        assert!(
            std::fs::read_to_string(&p)
                .unwrap()
                .contains("check_for_updates = false")
        );
    }

    #[test]
    fn try_load_missing_is_default() {
        let dir = tempfile::tempdir().unwrap();
        let s = Settings::try_load(&dir.path().join("nope.toml")).unwrap();
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn try_load_reads_a_valid_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(&p, "layout = \"petals\"\n").unwrap();
        assert_eq!(Settings::try_load(&p).unwrap().layout, Layout::Petals);
    }

    #[test]
    fn try_load_reports_a_parse_error_with_its_line() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(&p, "trigger = \"alt\"\nlayout = \"hexagons\"\n").unwrap();
        let err = Settings::try_load(&p).unwrap_err();
        assert!(
            matches!(err, SettingsError::Parse { line: Some(2), .. }),
            "{err:?}"
        );
        let text = err.to_string();
        assert!(text.starts_with("line 2: "), "{text}");
        assert!(!text.contains('\n'), "short reason is one line: {text}");
    }

    #[test]
    fn try_load_reports_a_read_error() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the file should be cannot be read as text.
        let err = Settings::try_load(dir.path()).unwrap_err();
        assert!(matches!(err, SettingsError::Read(_)), "{err:?}");
    }

    #[test]
    fn partial_file_keeps_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(&p, "trigger = \"alt\"\n").unwrap();
        let s = Settings::load(&p);
        assert_eq!(s.trigger, Modifier::Alt);
        // A file without `island_mode` keeps the classic island (see
        // `an_existing_file_without_the_key_keeps_the_classic_island`).
        assert_eq!(s.island_mode, IslandMode::Classic);
        assert_eq!(
            Settings {
                trigger: Modifier::Ctrl,
                ..s
            },
            Settings::default()
        );
    }

    #[test]
    fn unknown_and_duplicate_actions() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(&p, "actions = [\"copy\",\"teleport\",\"move\",\"copy\"]\n").unwrap();
        assert_eq!(Settings::load(&p).actions, [ActionId::Copy, ActionId::Move]);
    }

    #[test]
    fn no_valid_actions_falls_back_to_default_list() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(&p, "actions = [\"teleport\"]\n").unwrap();
        assert_eq!(Settings::load(&p).actions, default_actions());
    }

    #[test]
    fn roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("sub").join("settings.toml");
        let s = Settings {
            layout: Layout::Petals,
            trigger: Modifier::Alt,
            actions: vec![ActionId::Terminal, ActionId::Copy],
            copy_path_format: PathFormat::ShellQuoted,
            terminal: Some("com.googlecode.iterm2".into()),
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    fn write_temp(text: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        std::fs::write(&p, text).unwrap();
        (dir, p)
    }

    #[test]
    fn old_file_without_new_keys_loads_defaults() {
        let (_dir, p) = write_temp("layout = \"petals\"\n");
        let s = Settings::try_load(&p).unwrap();
        assert!(s.pinned_folders.is_empty());
        assert_eq!(s.move_hold_ms, 400);
        assert!(s.hidden_actions.is_empty());
        assert_eq!(s.action_rows().last(), Some(&last_action_row()));
    }

    /// The last row the Wheel page offers on this platform: Share where it is
    /// available, Convert elsewhere.
    fn last_action_row() -> (ActionId, bool) {
        let last = ActionId::ALL.iter().rev().find(|a| a.available());
        (*last.unwrap(), false)
    }

    #[test]
    fn unavailable_actions_are_dropped() {
        let (_dir, p) = write_temp(
            "actions = [\"copy\", \"pdf\", \"share\"]\naction_order = [\"pdf\", \"share\", \"copy\"]\n",
        );
        let shown = Settings::load(&p);
        // Hidden in a file of their own: an action both shown and hidden
        // counts as shown.
        let (_hidden_dir, hidden_p) =
            write_temp("actions = [\"copy\"]\nhidden_actions = [\"pdf\", \"share\"]\n");
        let hidden = Settings::load(&hidden_p);
        // PDF where macOS, Windows or Linux reads PDFs, Share on macOS only.
        let pdf = cfg!(any(target_os = "macos", target_os = "linux", windows));
        let share = cfg!(target_os = "macos");
        let offered = |list: &[ActionId]| {
            list.iter()
                .copied()
                .filter(|a| match a {
                    ActionId::Pdf => pdf,
                    ActionId::Share => share,
                    _ => true,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            shown.actions,
            offered(&[ActionId::Copy, ActionId::Pdf, ActionId::Share])
        );
        assert_eq!(
            shown.action_order,
            offered(&[ActionId::Pdf, ActionId::Share, ActionId::Copy])
        );
        assert_eq!(
            hidden.hidden_actions,
            offered(&[ActionId::Pdf, ActionId::Share])
        );
    }

    #[test]
    fn not_yet_placed_actions_are_only_available_ones() {
        let rows = Settings::default().action_rows();
        let has_pdf = rows.iter().any(|(a, _)| *a == ActionId::Pdf);
        assert_eq!(
            has_pdf,
            cfg!(any(target_os = "macos", target_os = "linux", windows))
        );
        assert!(rows.iter().all(|(a, _)| a.available()));
    }

    #[test]
    fn archive_is_off_by_default() {
        let rows = Settings::default().action_rows();
        assert!(rows.contains(&(ActionId::Archive, false)));
        assert!(!Settings::default().actions.contains(&ActionId::Archive));
    }

    #[test]
    fn convert_is_off_by_default() {
        let rows = Settings::default().action_rows();
        assert!(rows.contains(&(ActionId::Convert, false)));
        assert!(!Settings::default().actions.contains(&ActionId::Convert));
    }

    #[test]
    fn info_is_not_on_the_default_wheel() {
        assert!(!Settings::default().actions.contains(&ActionId::Info));
        let (_dir, p) = write_temp("actions = [\"copy\", \"info\"]\n");
        assert_eq!(Settings::load(&p).actions, [ActionId::Copy, ActionId::Info]);
    }

    #[test]
    fn hold_is_clamped_and_rounded() {
        for (raw, want) in [
            (50, 200),
            (1234, 1000),
            (449, 400),
            (450, 500),
            (u32::MAX, 1000),
        ] {
            let (_dir, p) = write_temp(&format!("move_hold_ms = {raw}\n"));
            assert_eq!(Settings::load(&p).move_hold_ms, want, "{raw}");
        }
    }

    #[test]
    fn pinned_folders_dedupe_and_cap() {
        let (_dir, p) = write_temp(
            "pinned_folders = [\"/a\", \"/b\", \"/a\", \"/c\", \"/d\", \"/e\", \"/f\", \"/g\", \"/h\", \"/i\"]\n",
        );
        let want: Vec<PathBuf> = ["/a", "/b", "/c", "/d", "/e", "/f", "/g"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(Settings::load(&p).pinned_folders, want);
    }

    #[test]
    fn action_in_both_lists_counts_as_shown() {
        let (_dir, p) = write_temp(
            "actions = [\"move\"]\nhidden_actions = [\"move\", \"copy\", \"copy\", \"teleport\"]\n",
        );
        let s = Settings::load(&p);
        assert_eq!(s.actions, [ActionId::Move]);
        assert_eq!(s.hidden_actions, [ActionId::Copy]);
    }

    #[test]
    fn action_rows_shown_then_hidden_then_new() {
        let (_dir, p) =
            write_temp("actions = [\"move\", \"copy\"]\nhidden_actions = [\"terminal\"]\n");
        let mut expected = vec![
            (ActionId::Move, true),
            (ActionId::Copy, true),
            (ActionId::Terminal, false),
            (ActionId::Pocket, false),
            (ActionId::CopyPath, false),
            (ActionId::CopyTo, false),
            (ActionId::Archive, false),
            (ActionId::Info, false),
            (ActionId::Convert, false),
        ];
        if ActionId::Pdf.available() {
            expected.push((ActionId::Pdf, false));
        }
        if ActionId::Share.available() {
            expected.push((ActionId::Share, false));
        }
        expected.push((ActionId::Rename, false));
        expected.push((ActionId::Markup, false));
        assert_eq!(Settings::load(&p).action_rows(), expected);
    }

    #[test]
    fn set_action_rows_round_trips_and_keeps_order() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let mut s = Settings::default();
        let mut rows = vec![
            (ActionId::Terminal, true),
            (ActionId::Move, true),
            (ActionId::Copy, true),
            (ActionId::CopyTo, false),
            (ActionId::Pocket, false),
            (ActionId::CopyPath, false),
            (ActionId::Archive, false),
            (ActionId::Info, false),
            (ActionId::Convert, false),
        ];
        if ActionId::Pdf.available() {
            rows.push((ActionId::Pdf, false));
        }
        if ActionId::Share.available() {
            rows.push((ActionId::Share, false));
        }
        rows.push((ActionId::Rename, false));
        rows.push((ActionId::Markup, false));
        assert!(s.set_action_rows(&rows));
        assert_eq!(s.action_rows(), rows);
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p).action_rows(), rows);
    }

    /// `rows` with the action `id` switched to `on`.
    fn toggled(rows: &[(ActionId, bool)], id: ActionId, on: bool) -> Vec<(ActionId, bool)> {
        rows.iter()
            .map(|&(a, shown)| (a, if a == id { on } else { shown }))
            .collect()
    }

    #[test]
    fn turning_an_action_off_keeps_its_place() {
        let mut s = Settings::default();
        let rows = toggled(&s.action_rows(), ActionId::Copy, false);
        assert!(s.set_action_rows(&rows));
        assert_eq!(s.action_rows(), rows);
        assert!(!s.actions.contains(&ActionId::Copy));
    }

    #[test]
    fn turning_an_action_on_keeps_its_place_and_wheel_order() {
        let mut s = Settings::default();
        let off = toggled(&s.action_rows(), ActionId::Copy, false);
        assert!(s.set_action_rows(&off));
        let on = toggled(&s.action_rows(), ActionId::Copy, true);
        assert!(s.set_action_rows(&on));
        assert_eq!(s.action_rows(), on);
        assert_eq!(s.actions, default_actions());
    }

    #[test]
    fn action_order_survives_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let mut s = Settings::default();
        let rows = toggled(&s.action_rows(), ActionId::Move, false);
        assert!(s.set_action_rows(&rows));
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p).action_rows(), rows);
    }

    #[test]
    fn hand_edited_actions_win_over_a_stale_order() {
        let (_dir, p) = write_temp(
            "actions = [\"move\", \"copy\"]\nhidden_actions = [\"terminal\"]\n\
             action_order = [\"copy\", \"terminal\", \"move\"]\n",
        );
        let rows = Settings::load(&p).action_rows();
        assert_eq!(
            rows[..3],
            [
                (ActionId::Move, true),
                (ActionId::Copy, true),
                (ActionId::Terminal, false),
            ]
        );
    }

    #[test]
    fn set_action_rows_refuses_all_hidden() {
        let mut s = Settings::default();
        let rows: Vec<_> = s
            .action_rows()
            .into_iter()
            .map(|(a, _)| (a, false))
            .collect();
        assert!(!s.set_action_rows(&rows));
        assert_eq!(s, Settings::default());
    }

    #[test]
    fn new_settings_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        let s = Settings {
            pinned_folders: vec![PathBuf::from("/Users/x/Projects"), PathBuf::from("/tmp")],
            move_hold_ms: 700,
            hidden_actions: vec![ActionId::Terminal],
            actions: vec![ActionId::Pocket, ActionId::CopyTo],
            ..Settings::default()
        };
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
    }

    #[test]
    fn move_row_moves_and_clamps() {
        let rows = || vec!['a', 'b', 'c', 'd'];
        let mut v = rows();
        move_row(&mut v, 0, 2);
        assert_eq!(v, ['b', 'c', 'a', 'd']);
        let mut v = rows();
        move_row(&mut v, 3, 0);
        assert_eq!(v, ['d', 'a', 'b', 'c']);
        let mut v = rows();
        move_row(&mut v, 1, 9);
        assert_eq!(v, ['a', 'c', 'd', 'b']);
    }

    #[test]
    fn pinned_folders_expand_a_leading_tilde() {
        let home = directories::BaseDirs::new()
            .expect("a home folder")
            .home_dir()
            .to_path_buf();
        let (_dir, p) = write_temp(&format!(
            // A literal string: a Windows path's `\` is not an escape there.
            "pinned_folders = [\"~/Work\", \"~\", '{}', \"~other/x\", \"/a/~/b\"]\n",
            home.join("Work").display()
        ));
        let want = [
            home.join("Work"),
            home.clone(),
            PathBuf::from("~other/x"),
            PathBuf::from("/a/~/b"),
        ];
        assert_eq!(Settings::load(&p).pinned_folders, want);
    }

    #[cfg(unix)]
    #[test]
    fn save_keeps_a_symlinked_file_a_symlink() {
        let dir = tempfile::tempdir().unwrap();
        let real_dir = dir.path().join("dotfiles");
        std::fs::create_dir(&real_dir).unwrap();
        let real = real_dir.join("vento.toml");
        std::fs::write(&real, "layout = \"petals\"\n").unwrap();
        let link = dir.path().join("settings.toml");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let s = Settings {
            move_hold_ms: 700,
            ..Settings::default()
        };
        s.save(&link).unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(Settings::try_load(&real).unwrap(), s);
        assert_eq!(Settings::try_load(&link).unwrap(), s);
        assert!(!real_dir.join("vento.toml.tmp").exists());
        assert!(!dir.path().join("settings.toml.tmp").exists());
    }

    #[test]
    fn save_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("settings.toml");
        Settings::default().save(&p).unwrap();
        Settings::default().save(&p).unwrap();
        assert!(!dir.path().join("settings.toml.tmp").exists());
        assert_eq!(Settings::try_load(&p).unwrap(), Settings::default());
    }
}
