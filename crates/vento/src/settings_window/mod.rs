//! The Settings window: an ordinary titled window with a sidebar of pages,
//! one per feature, opened from the panel's and the menu-bar menu's
//! Settings… (on Linux also by a second launch). Every control applies and
//! saves its change at once.
//!
//! The window is created on the first open and dropped once it has been
//! closed for [`crate::lazy_window::IDLE`], taking its native window and
//! renderer with it. A second open while it is open brings it forward.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::{Rc, Weak};
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use log::{debug, warn};
use slint::winit_030::winit::event::{ElementState, KeyEvent, WindowEvent};
use slint::winit_030::winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{
    CloseRequestResponse, ComponentHandle, Image, LogicalPosition, Model, ModelRc, SharedString,
    Timer, VecModel,
};
use vento_core::awake::{
    DEFAULT_TIMES, MAX_TIME, MAX_TIMES, MIN_TIME, duration_text, step_time, tidy_times,
};
use vento_core::destinations::{
    RecentDestinations, display_path, folder_exists, recent_path, ring_destinations,
};
use vento_core::geometry::{Layout, MAX_ACTIONS, Rect, screen_for};
use vento_core::i18n::dates::{day_month, time_hm};
use vento_core::i18n::errors::io_reason;
use vento_core::i18n::{LANGUAGES, fill, lookup, tr, trc};
use vento_core::paths::PathFormat;
use vento_core::settings::{
    Appearance, CARD_SECS_MAX, CARD_SECS_MIN, IslandMode, IslandPlace,
    IslandScreens as ScreensChoice, IslandShape, IslandSpot, MAX_MOVE_HOLD_MS, MAX_PINNED,
    MIN_MOVE_HOLD_MS, MOVE_HOLD_STEP_MS, PocketView, Settings, SettingsError, ShimmerEvery,
    ShimmerStyle, ThemeName, clamp_glass, is_reserved_shortcut, move_row, parse_shortcut,
};
use vento_core::shimmer::motion_reduced;
use vento_core::trigger::{Modifier, Modifiers};
use vento_core::update::state::UpdateState;
use vento_core::update::version::Version;
use vento_platform::{IslandHome, Platform, TerminalApp};

use crate::appearance::{self, show_menu_colors};
use crate::lazy_window::LazyWindow;
use crate::panel::{UpdateView, set_rows, update_view};
use crate::pocket::{Access, display_name, island_screen_key, to_image, virtual_offered};
use crate::settings_hub::SettingsHub;
use crate::ui::{ActionRow, FolderRow, Icons, PageItem, PanelIcons, SettingsWindow, Theme};
use crate::wheel::action_icon;

/// The window's size as it first opens, in logical points (matches
/// `settings_window.slint`).
const WIDTH: f64 = 680.0;
const HEIGHT: f64 = 520.0;

/// The choices of the window's segmented controls, in the order shown.
pub(crate) const APPEARANCES: [Appearance; 3] =
    [Appearance::System, Appearance::Light, Appearance::Dark];
pub(crate) const LAYOUTS: [Layout; 2] = [Layout::Honeycomb, Layout::Petals];
pub(crate) const TRIGGERS: [Modifier; 4] = [
    Modifier::Ctrl,
    Modifier::Alt,
    Modifier::Shift,
    Modifier::Meta,
];
/// What the Trigger choices are called: the Mac's names on a Mac, GNOME's
/// elsewhere.
#[cfg(target_os = "macos")]
pub(crate) const TRIGGER_NAMES: [&str; 4] = ["Control", "Option", "Shift", "Command"];
#[cfg(target_os = "linux")]
pub(crate) const TRIGGER_NAMES: [&str; 4] = ["Ctrl", "Alt", "Shift", "Super"];
#[cfg(windows)]
pub(crate) const TRIGGER_NAMES: [&str; 4] = ["Ctrl", "Alt", "Shift", "Win"];
const PATH_FORMATS: [PathFormat; 2] = [PathFormat::Plain, PathFormat::ShellQuoted];

/// What About's update row shows: the panel's card (`kind` 1 to 5, see
/// [`UpdateView`]), and when there is no card, up to date (`kind` 0), a
/// check that failed (6) or a check under way (7).
pub type AboutUpdateView = UpdateView;

/// About's update row for `state`, in the interface language. `running` is
/// the version of this copy and `now` the time in Unix seconds, which
/// "Checked today" is measured against.
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
pub fn about_update_view(state: &UpdateState, running: Version, now: i64) -> AboutUpdateView {
    about_update_view_in(state, running, now, &TimeZone::system())
}

/// [`about_update_view`] with days and clock times read in `zone`.
fn about_update_view_in(
    state: &UpdateState,
    running: Version,
    now: i64,
    zone: &TimeZone,
) -> AboutUpdateView {
    let row = |kind, title: String, detail: String| AboutUpdateView {
        kind,
        title,
        detail,
        ..AboutUpdateView::default()
    };
    match state {
        UpdateState::UpToDate { checked_at } => row(
            0,
            tr("You're up to date"),
            checked_at.map_or_else(String::new, |at| checked_text(at, now, zone)),
        ),
        UpdateState::Checking => row(7, tr("Checking for updates\u{2026}"), String::new()),
        UpdateState::CheckFailed { reason } => {
            row(6, tr("Couldn't check for updates"), reason.clone())
        }
        _ => update_view(state, running),
    }
}

/// When the last check ran: "Checked today at 10:42", or "Checked 5 Nov"
/// on another day.
fn checked_text(checked_at: i64, now: i64, zone: &TimeZone) -> String {
    let local = |seconds: i64| {
        Timestamp::from_second(seconds)
            .ok()
            .map(|t| t.to_zoned(zone.clone()).datetime())
    };
    let Some(at) = local(checked_at) else {
        return String::new();
    };
    if local(now).is_some_and(|now| now.date() == at.date()) {
        fill(
            &tr("Checked today at {time}"),
            &[("time", &time_hm(at.time()))],
        )
    } else {
        fill(&tr("Checked {date}"), &[("date", &day_month(at.date()))])
    }
}

/// The licences of Vento and of what it bundles: the README's License
/// section, which links each licence file.
const LICENSES_URL: &str = "https://github.com/fathialamre/vento#license";

/// Size of the Finder icons in the Move page, in points.
pub(crate) const FOLDER_ICON_PX: u32 = 16;

/// Why a recorded shortcut was refused, as the English text that
/// [`refusal_text`] translates.
const NOT_A_SHORTCUT: &str = "Use a modifier with a letter or digit";
const RESERVED_SHORTCUT: &str = "macOS uses this shortcut";
const UNUSABLE_SHORTCUT: &str = "This shortcut can't be used";

/// A page of the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    General,
    Wheel,
    Move,
    Pocket,
    Island,
    Clipboard,
    CopyFromScreen,
    Screenshots,
    KeepAwake,
    About,
}

impl Page {
    /// The page's number in the order above. The window picks the page's
    /// body by it (matches `settings_window.slint`), so a page's name can
    /// change with the language.
    fn id(self) -> i32 {
        self as i32
    }

    /// The page whose [`Page::key`] is `key`: the What's new window opens a
    /// feature's page by it.
    pub fn from_key(key: &str) -> Option<Page> {
        pages(true).into_iter().find(|page| page.key() == key)
    }

    /// The page's name in `closed_how_to` in the settings file.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Wheel => "wheel",
            Self::Move => "move",
            Self::Pocket => "pocket",
            Self::Island => "island",
            Self::Clipboard => "clipboard",
            Self::CopyFromScreen => "copy_from_screen",
            Self::Screenshots => "screenshots",
            Self::KeepAwake => "keep_awake",
            Self::About => "about",
        }
    }

    /// The page's name, in the sidebar and over the page, in the interface
    /// language. Shown only: the page is told apart by [`Page::id`].
    fn label(self) -> String {
        match self {
            Self::General => tr("General"),
            Self::Wheel => tr("Wheel"),
            // The wheel's action "Move" is a verb: "نقل"; the page is "النقل".
            Self::Move => trc("page", "Move"),
            Self::Pocket => tr("Pocket"),
            Self::Island => tr("Island"),
            Self::Clipboard => tr("Clipboard"),
            Self::CopyFromScreen => tr("Copy from screen"),
            Self::Screenshots => tr("Screenshots"),
            Self::KeepAwake => tr("Keep Awake"),
            Self::About => tr("About"),
        }
    }

    /// The page's icon in the sidebar.
    fn icon(self, window: &SettingsWindow) -> Image {
        let icons = window.global::<Icons>();
        let panel = window.global::<PanelIcons>();
        match self {
            Self::General => panel.get_general(),
            Self::Wheel => panel.get_wheel(),
            Self::Move => icons.get_move(),
            Self::Pocket => icons.get_pocket(),
            Self::Island => panel.get_island(),
            Self::Clipboard => icons.get_clipboard(),
            Self::CopyFromScreen => panel.get_scan_text(),
            Self::Screenshots => icons.get_photo(),
            Self::KeepAwake => panel.get_awake(),
            Self::About => icons.get_info(),
        }
    }
}

/// The window's pages in sidebar order; Copy from screen only where this
/// computer can read text from the screen.
pub fn pages(screen_text_supported: bool) -> Vec<Page> {
    use Page::*;
    [
        General,
        Wheel,
        Move,
        Pocket,
        Island,
        Clipboard,
        CopyFromScreen,
        Screenshots,
        KeepAwake,
        About,
    ]
    .into_iter()
    .filter(|&page| page != CopyFromScreen || screen_text_supported)
    .collect()
}

/// Opens or closes `page`'s How to card in `settings`.
fn set_how_to_open(settings: &mut Settings, page: Page, open: bool) {
    settings.closed_how_to.retain(|k| k != page.key());
    if !open {
        settings.closed_how_to.push(page.key().to_owned());
    }
}

/// Which of vento's shortcuts is meant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutFor {
    /// Opens the island on the Pocket.
    Pocket,
    /// Opens the island on the clipboard history.
    Clipboard,
    /// Starts Copy from screen.
    ScreenText,
}

impl ShortcutFor {
    /// The two other shortcuts.
    fn others(self) -> [Self; 2] {
        match self {
            Self::Pocket => [Self::Clipboard, Self::ScreenText],
            Self::Clipboard => [Self::Pocket, Self::ScreenText],
            Self::ScreenText => [Self::Pocket, Self::Clipboard],
        }
    }

    /// This shortcut as `settings` saves it.
    fn saved(self, settings: &Settings) -> &str {
        match self {
            Self::Pocket => &settings.pocket_shortcut,
            Self::Clipboard => &settings.clipboard_shortcut,
            Self::ScreenText => &settings.screen_text_shortcut,
        }
    }

    /// Saves `spec` as this shortcut in `settings`.
    fn save_to(self, settings: &mut Settings, spec: &str) {
        match self {
            Self::Pocket => settings.pocket_shortcut = spec.to_owned(),
            Self::Clipboard => settings.clipboard_shortcut = spec.to_owned(),
            Self::ScreenText => settings.screen_text_shortcut = spec.to_owned(),
        }
    }

    /// Where the shortcut's refusal is kept in
    /// [`SettingsWindowController::refusals`].
    fn index(self) -> usize {
        match self {
            Self::Pocket => 0,
            Self::Clipboard => 1,
            Self::ScreenText => 2,
        }
    }

    /// Why a recorded shortcut equal to this one is refused: the English
    /// text, which [`refusal_text`] translates.
    fn in_use(self) -> &'static str {
        match self {
            Self::Pocket => "The Pocket uses this shortcut",
            Self::Clipboard => "The Clipboard uses this shortcut",
            Self::ScreenText => "Copy from screen uses this shortcut",
        }
    }
}

/// Registers a shortcut in place of its current one, or says why it cannot
/// be registered.
pub type TryShortcut = Box<dyn Fn(ShortcutFor, &str) -> Result<(), String>>;

/// What the Screenshots page asks of the island's screenshots.
pub struct ShotsLink {
    /// Whether the folder is being read, and the folder.
    pub access: Box<dyn Fn() -> (Access, PathBuf)>,
    /// Reads the folder again: the page was opened.
    pub touch: Box<dyn Fn()>,
}

/// What About's update row and link do.
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
pub struct AboutUpdateActions {
    /// Update, or Restart once the update is ready.
    pub update: Box<dyn Fn()>,
    /// Cancel the download.
    pub cancel: Box<dyn Fn()>,
    /// See what's new.
    pub notes: Box<dyn Fn()>,
    /// Try again.
    pub retry: Box<dyn Fn()>,
    /// Check for an update now.
    pub check_now: Box<dyn Fn()>,
}

/// Opens, fills and closes the Settings window.
pub struct SettingsWindowController {
    platform: Rc<dyn Platform>,
    hub: Rc<SettingsHub>,
    /// The window while it is open, and for a while after it closes. Use
    /// [`SettingsWindowController::window`] or
    /// [`SettingsWindowController::existing`].
    window: LazyWindow<SettingsWindow>,
    /// The page the window was on when it last closed, which it opens on.
    page: Cell<Page>,
    /// Whether the window has a Copy from screen page.
    screen_text_supported: bool,
    /// Folders recently moved or copied to, shared with the wheel and the
    /// executor.
    recent: Rc<RefCell<RecentDestinations>>,
    /// Registers a new Pocket, Clipboard or Copy from screen shortcut
    /// (freeing its old one first).
    try_shortcut: TryShortcut,
    /// Empties the clipboard history at once, with no Undo.
    on_clear_history: Box<dyn Fn()>,
    /// How the Screenshots page reaches the island's screenshots.
    shots: ShotsLink,
    /// The Screenshots page has read the folder again since it was shown
    /// last (once per visit, however it was shown).
    shots_touched: Cell<bool>,
    /// The shortcut the recording field is for.
    recording: Cell<ShortcutFor>,
    /// Why each shortcut was last refused (indexed by [`ShortcutFor::index`]),
    /// as the English text, so the line under the field can be written again
    /// in another language.
    refusals: [Cell<Option<&'static str>>; 3],
    /// The home folder, shown as `~` in folder places.
    home: Option<PathBuf>,
    /// The Wheel page's action rows.
    actions: Rc<VecModel<ActionRow>>,
    /// The Move page's pinned and recent folder rows, and the folders the
    /// recent rows stand for.
    pinned: Rc<VecModel<FolderRow>>,
    recent_rows: Rc<VecModel<FolderRow>>,
    recent_paths: RefCell<Vec<PathBuf>>,
    /// Finder icons of the listed folders, by path (`None`: it has none).
    folder_icons: RefCell<HashMap<PathBuf, Option<Image>>>,
    /// The installed terminals, as the Terminal menu lists them.
    terminals: RefCell<Vec<TerminalApp>>,
    /// The time the Keep Awake page's Add adds, in minutes.
    awake_new: Cell<u32>,
    /// The window has been placed since it was made (a new window opens
    /// centred; one shown again stays where the user left it).
    placed: Cell<bool>,
    open: Cell<bool>,
    /// The modifier keys held now, for the shortcut recorder.
    modifiers: Cell<ModifiersState>,
    /// Runs when the user turns to the window; main sets it to close the
    /// Quick panel and the Info window.
    on_activated: RefCell<Option<Box<dyn Fn()>>>,
    /// Runs when About's Set up Vento again is pressed; main sets it to
    /// open the Welcome window.
    on_open_welcome: RefCell<Option<Box<dyn Fn()>>>,
    /// Runs when About's What's new View is pressed.
    on_open_whats_new: RefCell<Option<Box<dyn Fn()>>>,
    /// What About's update row shows, for the next window and the open one,
    /// and what its buttons do. Where there are no actions (this platform
    /// does not update itself) the row and the automatic check are left out.
    update: RefCell<AboutUpdateView>,
    on_update: RefCell<Option<AboutUpdateActions>>,
    /// Whether another vento window (the Quick panel, the Info window) is
    /// open; main sets it. That window keeps the focus when this one closes.
    other_window_open: RefCell<Option<Box<dyn Fn() -> bool>>>,
    this: Weak<Self>,
}

impl SettingsWindowController {
    /// Creates the (closed) window controller; the window comes with the
    /// first open. `recent` is the recent-folders list the wheel and the
    /// executor share; `screen_text_supported` says whether the window has
    /// a Copy from screen page; `try_shortcut` registers a recorded Pocket,
    /// Clipboard or Copy from screen shortcut; `on_clear_history` empties
    /// the clipboard history; `shots` is the page of the screenshots.
    pub fn new(
        platform: Rc<dyn Platform>,
        hub: Rc<SettingsHub>,
        recent: Rc<RefCell<RecentDestinations>>,
        screen_text_supported: bool,
        try_shortcut: TryShortcut,
        on_clear_history: Box<dyn Fn()>,
        shots: ShotsLink,
    ) -> Rc<Self> {
        let controller = Rc::new_cyclic(|this| Self {
            platform,
            hub,
            window: LazyWindow::new(),
            page: Cell::new(Page::General),
            screen_text_supported,
            recent,
            try_shortcut,
            on_clear_history,
            shots,
            shots_touched: Cell::new(false),
            recording: Cell::new(ShortcutFor::Pocket),
            refusals: [Cell::new(None), Cell::new(None), Cell::new(None)],
            home: std::env::var_os("HOME").map(PathBuf::from),
            actions: Rc::new(VecModel::default()),
            pinned: Rc::new(VecModel::default()),
            recent_rows: Rc::new(VecModel::default()),
            recent_paths: RefCell::new(Vec::new()),
            folder_icons: RefCell::new(HashMap::new()),
            terminals: RefCell::new(Vec::new()),
            awake_new: Cell::new(NEW_AWAKE_TIME),
            placed: Cell::new(false),
            open: Cell::new(false),
            modifiers: Cell::new(ModifiersState::empty()),
            on_activated: RefCell::new(None),
            on_open_welcome: RefCell::new(None),
            on_open_whats_new: RefCell::new(None),
            update: RefCell::new(AboutUpdateView::default()),
            on_update: RefCell::new(None),
            other_window_open: RefCell::new(None),
            this: this.clone(),
        });
        // A saved change clears the load error: drop the notice with it.
        // A hand edit picked up on opening, or a change made elsewhere,
        // changes what the controls show. With no window there are no
        // controls to update.
        let this = Rc::downgrade(&controller);
        controller.hub.on_change(Box::new(move |_, _| {
            if let Some(controller) = this.upgrade() {
                controller.show_notice();
                controller.show_settings();
            }
        }));
        controller
    }

    /// Has the window call `f` when the user turns to it: a click in it, or
    /// it becoming the key window. The Quick panel and the Info window stay
    /// above every other window, and their watch for clicks outside them
    /// only sees clicks in other apps, so main closes them from here.
    pub fn set_on_activated(&self, f: Box<dyn Fn()>) {
        *self.on_activated.borrow_mut() = Some(f);
    }

    /// Has About's Set up Vento again call `f`.
    pub fn set_on_open_welcome(&self, f: Box<dyn Fn()>) {
        *self.on_open_welcome.borrow_mut() = Some(f);
    }

    /// Has About's What's new View call `f`.
    pub fn set_on_open_whats_new(&self, f: Box<dyn Fn()>) {
        *self.on_open_whats_new.borrow_mut() = Some(f);
    }

    /// Turns About's update row and automatic check on, and has their
    /// buttons call `actions`.
    #[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
    pub fn set_on_update(&self, actions: AboutUpdateActions) {
        *self.on_update.borrow_mut() = Some(actions);
        if let Some(window) = self.existing() {
            window.set_updates_supported(true);
        }
    }

    /// Shows `view` on About's update row: now when the window exists, and
    /// on every window made after.
    #[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
    pub fn set_update(&self, view: AboutUpdateView) {
        *self.update.borrow_mut() = view;
        if let Some(window) = self.existing() {
            self.show_update_on(&window);
        }
    }

    fn show_update_on(&self, window: &SettingsWindow) {
        let view = self.update.borrow();
        window.set_update_kind(view.kind);
        window.set_update_title(view.title.as_str().into());
        window.set_update_detail(view.detail.as_str().into());
        window.set_update_progress(view.progress);
        window.set_update_can_retry(view.can_retry);
    }

    /// Runs the update action `pick` names, if updates are on.
    fn run_update(&self, pick: impl Fn(&AboutUpdateActions) -> &dyn Fn()) {
        if let Some(actions) = self.on_update.borrow().as_ref() {
            pick(actions)();
        }
    }

    /// Has the window ask `f` whether another vento window is open as it
    /// closes: focus is then left with that window instead of handed back
    /// to the app that had it.
    pub fn set_other_window_open(&self, f: Box<dyn Fn() -> bool>) {
        *self.other_window_open.borrow_mut() = Some(f);
    }

    /// The window, created and connected if there is none.
    ///
    /// # Panics
    /// If the Slint window cannot be created.
    fn window(&self) -> SettingsWindow {
        self.window.get_or_create(|| {
            let window = SettingsWindow::new().expect("cannot create the settings window");
            // A Mac-window page rather than the panel's tint.
            window.global::<Theme>().set_clean(true);
            appearance::follow(&window, appearance::Look::Full);
            window.set_actions(ModelRc::from(self.actions.clone()));
            window.set_pinned(ModelRc::from(self.pinned.clone()));
            window.set_recent(ModelRc::from(self.recent_rows.clone()));
            window.set_screen_text_supported(self.screen_text_supported);
            window.set_shots_macos(cfg!(target_os = "macos"));
            let trigger_names: Vec<SharedString> = TRIGGER_NAMES.map(Into::into).into();
            window.set_trigger_names(ModelRc::from(trigger_names.as_slice()));
            window.set_version(env!("CARGO_PKG_VERSION").into());
            window.set_updates_supported(self.on_update.borrow().is_some());
            self.show_update_on(&window);
            let theme_names: Vec<SharedString> =
                ThemeName::ALL.iter().map(|t| t.label().into()).collect();
            window.set_theme_names(ModelRc::from(theme_names.as_slice()));
            let pages = pages(self.screen_text_supported);
            let items: Vec<PageItem> = pages
                .iter()
                .map(|&page| PageItem {
                    icon: page.icon(&window),
                    label: page.label().into(),
                    id: page.id(),
                })
                .collect();
            window.set_pages(ModelRc::new(VecModel::from(items)));
            window.set_page(choice_index(&pages, self.page.get()));
            // A new window opens centred.
            self.placed.set(false);
            self.connect(&window);
            window
        })
    }

    /// The window, if it has one now.
    fn existing(&self) -> Option<SettingsWindow> {
        self.window.get()
    }

    /// Shows or hides the Wheel page's note that the wheel is full.
    fn show_wheel_full(&self, full: bool) {
        if let Some(window) = self.existing() {
            window.set_wheel_full(full);
        }
    }

    fn connect(&self, window: &SettingsWindow) {
        let this = self.this.clone();
        window.window().on_close_requested(move || {
            if let Some(controller) = this.upgrade() {
                controller.close();
            }
            CloseRequestResponse::KeepWindowShown
        });
        let this = self.this.clone();
        window.window().on_winit_window_event(move |_, event| {
            let Some(controller) = this.upgrade() else {
                return EventResult::Propagate;
            };
            controller.turned_to(turn(event));
            match event {
                WindowEvent::ModifiersChanged(modifiers) => {
                    controller.modifiers.set(modifiers.state());
                }
                WindowEvent::KeyboardInput {
                    event,
                    is_synthetic: false,
                    ..
                } if controller.is_recording() => return controller.shortcut_key(event),
                _ => {}
            }
            EventResult::Propagate
        });
        let this = self.this.clone();
        window.on_close_requested(move || {
            if let Some(controller) = this.upgrade() {
                controller.close();
            }
        });
        let this = self.this.clone();
        window.on_open_settings_file(move || {
            if let Some(controller) = this.upgrade() {
                crate::tray::open_settings_file(&*controller.platform);
            }
        });
        let this = self.this.clone();
        window.on_open_welcome(move || {
            if let Some(controller) = this.upgrade()
                && let Some(f) = controller.on_open_welcome.borrow().as_ref()
            {
                f();
            }
        });
        window.on_open_licenses(|| open_link(LICENSES_URL));
        let this = self.this.clone();
        window.on_open_whats_new(move || {
            if let Some(controller) = this.upgrade()
                && let Some(f) = controller.on_open_whats_new.borrow().as_ref()
            {
                f();
            }
        });
        self.connect_update(window);
        self.connect_controls(window);
    }

    /// Every control applies its change at once.
    fn connect_controls(&self, window: &SettingsWindow) {
        let this = self.this.clone();
        window.on_appearance_chosen(move |i| {
            if let (Some(controller), Some(appearance)) = (this.upgrade(), choice(&APPEARANCES, i))
            {
                controller.apply(|s| s.appearance = appearance);
            }
        });
        let this = self.this.clone();
        window.on_language_chosen(move |i| {
            if let Some(controller) = this.upgrade() {
                let setting = language_setting(i);
                controller.apply(|s| s.language = setting.clone());
            }
        });
        let this = self.this.clone();
        window.on_theme_chosen(move |i| {
            if let (Some(controller), Some(theme)) = (this.upgrade(), choice(&ThemeName::ALL, i)) {
                controller.apply(|s| s.theme = theme);
            }
        });
        let this = self.this.clone();
        window.on_layout_chosen(move |i| {
            if let (Some(controller), Some(layout)) = (this.upgrade(), choice(&LAYOUTS, i)) {
                controller.apply(|s| s.layout = layout);
            }
        });
        let this = self.this.clone();
        window.on_action_toggled(move |i, on| {
            if let (Some(controller), Ok(i)) = (this.upgrade(), usize::try_from(i)) {
                // Refused when the wheel is full: the page says so until the
                // next change to the list. `apply` runs the change on a copy
                // first, so the answer is the one for the settings on disk.
                let refused = Cell::new(false);
                controller.apply(|s| refused.set(!show_action(s, i, on)));
                controller.show_wheel_full(refused.get());
            }
        });
        let this = self.this.clone();
        window.on_action_moved(move |from, to| {
            if let (Some(controller), Ok(from), Ok(to)) =
                (this.upgrade(), usize::try_from(from), usize::try_from(to))
            {
                controller.apply(|s| move_action(s, from, to));
                controller.show_wheel_full(false);
            }
        });
        let this = self.this.clone();
        window.on_trigger_chosen(move |i| {
            if let (Some(controller), Some(trigger)) = (this.upgrade(), choice(&TRIGGERS, i)) {
                controller.apply(|s| s.trigger = trigger);
            }
        });
        let this = self.this.clone();
        window.on_terminal_chosen(move |i| {
            let Some(controller) = this.upgrade() else {
                return;
            };
            let id = usize::try_from(i)
                .ok()
                .and_then(|i| controller.terminals.borrow().get(i).map(|t| t.id.clone()));
            if let Some(id) = id {
                controller.apply(|s| s.terminal = Some(id.clone()));
            }
        });
        let this = self.this.clone();
        window.on_path_format_chosen(move |i| {
            if let (Some(controller), Some(format)) = (this.upgrade(), choice(&PATH_FORMATS, i)) {
                controller.apply(|s| s.copy_path_format = format);
            }
        });
        self.connect_move_page(window);
        let this = self.this.clone();
        window.on_remove_after_drop_toggled(move |on| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| s.pocket_remove_after_drop = on);
            }
        });
        let this = self.this.clone();
        window.on_keep_copies_toggled(move |on| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| s.pocket_keep_copies = on);
            }
        });
        let this = self.this.clone();
        window.on_pocket_view_chosen(move |i| {
            if let (Some(controller), Some(look)) = (this.upgrade(), choice(&PocketView::ALL, i)) {
                controller.apply(|s| s.pocket_view = look);
            }
        });
        let this = self.this.clone();
        window.on_island_mode_chosen(move |i| {
            if let (Some(controller), Some(mode)) = (this.upgrade(), choice(&IslandMode::ALL, i)) {
                controller.apply(|s| s.island_mode = mode);
            }
        });
        let this = self.this.clone();
        window.on_island_shape_chosen(move |i| {
            if let (Some(controller), Some(shape)) = (this.upgrade(), choice(&IslandShape::ALL, i))
            {
                controller.apply(|s| s.island_shape = shape);
            }
        });
        let this = self.this.clone();
        window.on_island_screens_chosen(move |i| {
            if let (Some(controller), Some(screens)) =
                (this.upgrade(), choice(&ScreensChoice::ALL, i))
            {
                controller.apply(|s| s.island_screens = screens);
            }
        });
        let this = self.this.clone();
        window.on_island_place_chosen(move |i| {
            if let (Some(controller), Some(place)) = (this.upgrade(), choice(&IslandPlace::ALL, i))
            {
                // The screen the island is on now, or the global place.
                let screens = IslandScreens::of(&*controller.platform);
                controller.apply(|s| {
                    let screen = screens.key(s);
                    s.set_island_spot(screen.as_deref(), IslandSpot::Side(place));
                });
            }
        });
        let this = self.this.clone();
        window.on_island_each_screen_toggled(move |on| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| s.island_place_each_screen = on);
            }
        });
        let this = self.this.clone();
        window.on_island_glass_changed(move |v| {
            if let Some(controller) = this.upgrade() {
                let v = u32::try_from(v).unwrap_or(0);
                controller.apply(|s| apply_glass(s, v));
            }
        });
        let this = self.this.clone();
        window.on_island_shimmer_chosen(move |i| {
            if let (Some(controller), Some(style)) = (this.upgrade(), choice(&ShimmerStyle::ALL, i))
            {
                controller.apply(|s| s.island_shimmer = style);
            }
        });
        let this = self.this.clone();
        window.on_island_shimmer_every_chosen(move |i| {
            if let (Some(controller), Some(every)) = (this.upgrade(), choice(&ShimmerEvery::ALL, i))
            {
                controller.apply(|s| s.island_shimmer_every = every);
            }
        });
        let this = self.this.clone();
        window.on_island_shimmer_needs_items_toggled(move |on| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| s.island_shimmer_needs_items = on);
            }
        });
        let this = self.this.clone();
        window.on_island_follow_reduce_toggled(move |on| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| s.island_reduce_motion = on);
            }
        });
        let this = self.this.clone();
        window.on_island_jobs_toggled(move |on| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| s.island_jobs = on);
            }
        });
        let this = self.this.clone();
        window.on_shake_to_open_toggled(move |on| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| s.shake_to_open = on);
            }
        });
        self.connect_clipboard_page(window);
        self.connect_screenshots_page(window);
        let this = self.this.clone();
        window.on_awake_screen_off_toggled(move |on| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| s.keep_awake_screen_off = on);
            }
        });
        self.connect_awake_page(window);
        let this = self.this.clone();
        window.on_how_to_toggled(move |id, open| {
            let Some(page) = pages(true).into_iter().find(|p| p.id() == id) else {
                return;
            };
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| set_how_to_open(s, page, open));
            }
        });
        // While recording, the menu bar is away, so ⌘Q and ⌘H reach the
        // recorder instead of quitting or hiding vento.
        let this = self.this.clone();
        window.on_shortcut_recording_started(move || {
            if let Some(controller) = this.upgrade() {
                controller.recording.set(ShortcutFor::Pocket);
                controller.platform.suspend_app_menu();
            }
        });
        let this = self.this.clone();
        window.on_clip_shortcut_recording_started(move || {
            if let Some(controller) = this.upgrade() {
                controller.recording.set(ShortcutFor::Clipboard);
                controller.platform.suspend_app_menu();
            }
        });
        let this = self.this.clone();
        window.on_screen_shortcut_recording_started(move || {
            if let Some(controller) = this.upgrade() {
                controller.recording.set(ShortcutFor::ScreenText);
                controller.platform.suspend_app_menu();
            }
        });
        let this = self.this.clone();
        window.on_shortcut_recording_stopped(move || {
            if let Some(controller) = this.upgrade() {
                controller.platform.restore_app_menu();
            }
        });
    }

    fn connect_awake_page(&self, window: &SettingsWindow) {
        let this = self.this.clone();
        window.on_awake_time_removed(move |i| {
            if let (Some(controller), Ok(i)) = (this.upgrade(), usize::try_from(i)) {
                controller.apply(|s| remove_awake_time(s, i));
            }
        });
        let this = self.this.clone();
        window.on_awake_times_restored(move || {
            if let Some(controller) = this.upgrade() {
                controller.apply(restore_awake_times);
            }
        });
        let this = self.this.clone();
        window.on_awake_new_stepped(move |steps| {
            let Some(controller) = this.upgrade() else {
                return;
            };
            let new = step_time(controller.awake_new.get(), steps > 0);
            controller.awake_new.set(new);
            if let Some(window) = controller.existing() {
                controller.show_awake(&window, &controller.hub.current());
            }
        });
        let this = self.this.clone();
        window.on_awake_time_added(move || {
            if let Some(controller) = this.upgrade() {
                let new = controller.awake_new.get();
                controller.apply(|s| add_awake_time(s, new));
            }
        });
        let this = self.this.clone();
        window.on_awake_start_chosen(move |i| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| choose_awake_start(s, i));
            }
        });
    }

    /// About's update row and the automatic check.
    fn connect_update(&self, window: &SettingsWindow) {
        let this = self.this.clone();
        window.on_check_automatically_toggled(move |on| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| s.check_for_updates = on);
            }
        });
        let this = self.this.clone();
        window.on_check_now(move || {
            if let Some(controller) = this.upgrade() {
                controller.run_update(|a| &*a.check_now);
            }
        });
        let this = self.this.clone();
        window.on_update_clicked(move || {
            if let Some(controller) = this.upgrade() {
                controller.run_update(|a| &*a.update);
            }
        });
        let this = self.this.clone();
        window.on_update_cancel_clicked(move || {
            if let Some(controller) = this.upgrade() {
                controller.run_update(|a| &*a.cancel);
            }
        });
        let this = self.this.clone();
        window.on_update_notes_clicked(move || {
            if let Some(controller) = this.upgrade() {
                controller.run_update(|a| &*a.notes);
            }
        });
        let this = self.this.clone();
        window.on_update_retry_clicked(move || {
            if let Some(controller) = this.upgrade() {
                controller.run_update(|a| &*a.retry);
            }
        });
    }

    fn connect_clipboard_page(&self, window: &SettingsWindow) {
        let this = self.this.clone();
        window.on_clip_history_toggled(move |on| {
            let Some(controller) = this.upgrade() else {
                return;
            };
            // Turning the history off disables its shortcut field.
            if !on
                && let Some(window) = controller.existing()
                && window.get_clip_shortcut_recording()
            {
                window.invoke_stop_recording();
            }
            controller.apply(|s| s.clipboard_history = on);
        });
        let this = self.this.clone();
        window.on_clip_history_cleared(move || {
            if let Some(controller) = this.upgrade() {
                (controller.on_clear_history)();
            }
        });
    }

    fn connect_screenshots_page(&self, window: &SettingsWindow) {
        let this = self.this.clone();
        window.on_shots_toggled(move |on| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| s.screenshots = on);
            }
        });
        let this = self.this.clone();
        window.on_shot_card_toggled(move |on| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| s.screenshot_card = on);
            }
        });
        let this = self.this.clone();
        window.on_shot_card_stepped(move |steps| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| step_card_secs(s, steps));
            }
        });
        let this = self.this.clone();
        window.on_shots_show_folder(move || {
            if let Some(controller) = this.upgrade() {
                controller.show_shots_folder();
            }
        });
        window.on_shots_open_privacy(|| {
            if let Err(e) = vento_platform::open_files_privacy() {
                warn!("cannot open the Files & Folders settings: {e}");
            }
        });
        let this = self.this.clone();
        window.on_page_shown(move |id| {
            if let Some(controller) = this.upgrade() {
                controller.page_shown(id);
            }
        });
    }

    /// The window turned to the page with id `id` (or opened on it): the
    /// Screenshots page reads the folder again, so a folder the system
    /// asks about after an update is asked about now, and a denied one is
    /// tried again.
    fn page_shown(&self, id: i32) {
        if id != Page::Screenshots.id() {
            self.shots_touched.set(false);
        } else if self.is_open() && !self.shots_touched.replace(true) {
            (self.shots.touch)();
            self.show_shots();
        }
    }

    /// Opens the screenshot folder in the file manager.
    fn show_shots_folder(&self) {
        let (_, folder) = (self.shots.access)();
        if folder.as_os_str().is_empty() {
            return;
        }
        if let Err(e) = self.platform.open_paths(&[folder]) {
            warn!("cannot open the screenshot folder: {e}");
        }
    }

    /// Shows the screenshot folder and whether it cannot be read, as the
    /// island's screenshots have them now. Main calls it again whenever a
    /// listing changes the access.
    pub fn show_shots(&self) {
        let Some(window) = self.existing() else {
            return;
        };
        let (access, folder) = (self.shots.access)();
        window.set_shots_folder(display_path(&folder, self.home.as_deref()).into());
        window.set_shots_denied(access == Access::Denied);
        window.set_shots_reveal_label(crate::info::reveal_label().into());
    }

    fn connect_move_page(&self, window: &SettingsWindow) {
        let this = self.this.clone();
        window.on_add_folder(move || {
            if let Some(controller) = this.upgrade() {
                controller.add_folder();
            }
        });
        let this = self.this.clone();
        window.on_pinned_moved(move |from, to| {
            if let (Some(controller), Ok(from), Ok(to)) =
                (this.upgrade(), usize::try_from(from), usize::try_from(to))
            {
                controller.apply(|s| move_row(&mut s.pinned_folders, from, to));
            }
        });
        let this = self.this.clone();
        window.on_unpinned(move |i| {
            if let (Some(controller), Ok(i)) = (this.upgrade(), usize::try_from(i)) {
                controller.apply(|s| unpin_folder(s, i));
            }
        });
        let this = self.this.clone();
        window.on_recent_pinned(move |i| {
            let Some(controller) = this.upgrade() else {
                return;
            };
            let folder = usize::try_from(i)
                .ok()
                .and_then(|i| controller.recent_paths.borrow().get(i).cloned());
            if let Some(folder) = folder {
                controller.apply(|s| pin_folder(s, &folder));
            }
        });
        let this = self.this.clone();
        window.on_recent_cleared(move || {
            if let Some(controller) = this.upgrade() {
                controller.clear_recent();
            }
        });
        let this = self.this.clone();
        window.on_hold_stepped(move |steps| {
            if let Some(controller) = this.upgrade() {
                controller.apply(|s| step_hold(s, steps));
            }
        });
    }

    /// Shows the folder picker and pins the folder chosen. Does nothing
    /// when the pinned list is full.
    fn add_folder(&self) {
        if self.hub.current().pinned_folders.len() >= MAX_PINNED {
            return;
        }
        let this = self.this.clone();
        self.platform.pick_folder(
            None,
            Box::new(move |picked| {
                let Some(controller) = this.upgrade() else {
                    return;
                };
                // The picker had the key focus. Its focus changes may still
                // be on their way when it closes, so the window takes the
                // focus back on the next turn of the event loop.
                let again = controller.this.clone();
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(controller) = again.upgrade() {
                        controller.regain_focus();
                    }
                });
                if let Some(folder) = picked {
                    controller.apply(|s| pin_folder(s, &folder));
                }
            }),
        );
    }

    /// Tells main the user turned to the window, at once for `Turn::Now`,
    /// and for `Turn::IfStillKey` on the next turn of the event loop if the
    /// window is still key then.
    fn turned_to(&self, turn: Turn) {
        match turn {
            Turn::No => {}
            Turn::Now => self.activated(),
            Turn::IfStillKey => {
                let this = self.this.clone();
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(controller) = this.upgrade()
                        && controller.is_open()
                        && controller.has_focus()
                    {
                        controller.activated();
                    }
                });
            }
        }
    }

    fn activated(&self) {
        if let Some(f) = self.on_activated.borrow().as_ref() {
            f();
        }
    }

    /// Whether the window is the key window (it takes the keyboard).
    fn has_focus(&self) -> bool {
        self.existing()
            .and_then(|window| window.window().with_winit_window(|w| w.has_focus()))
            .unwrap_or(false)
    }

    /// Whether another vento window is open, as main says.
    fn other_window_open(&self) -> bool {
        self.other_window_open
            .borrow()
            .as_ref()
            .is_some_and(|f| f())
    }

    /// Makes the open window the key window again.
    fn regain_focus(&self) {
        let Some(window) = self.existing().filter(|_| self.is_open()) else {
            return;
        };
        self.platform.activate_app();
        window.window().with_winit_window(|w| w.focus_window());
    }

    /// Forgets every recent folder and saves the empty list. A failed save
    /// is logged.
    fn clear_recent(&self) {
        {
            let mut recent = self.recent.borrow_mut();
            recent.clear();
            if let Err(e) = recent.save(&recent_path()) {
                warn!("cannot save the recent folders: {e}");
            }
        }
        if let Some(window) = self.existing() {
            self.show_folders(&window, &self.hub.current());
        }
    }

    /// A key press while the shortcut field records: a combination ends the
    /// recording, and the window's own key handling never sees it. Esc (the
    /// field cancels) and modifier keys (it keeps listening) go on to the
    /// field.
    fn shortcut_key(&self, event: &KeyEvent) -> EventResult {
        if event.state != ElementState::Pressed {
            return EventResult::Propagate;
        }
        match key_press(self.modifiers.get(), event.physical_key) {
            KeyPress::Cancel | KeyPress::Modifier => EventResult::Propagate,
            KeyPress::Combo(spec) => {
                if !event.repeat {
                    self.record_shortcut(&spec);
                }
                EventResult::PreventDefault
            }
        }
    }

    /// Whether a shortcut field is waiting for a key combination.
    fn is_recording(&self) -> bool {
        self.existing().is_some_and(|window| {
            window.get_shortcut_recording()
                || window.get_clip_shortcut_recording()
                || window.get_screen_shortcut_recording()
        })
    }

    /// Ends the recording with `spec` and applies it to the shortcut being
    /// recorded the way [`apply_shortcut`] says: the reason a refused one
    /// was refused shows under its field, a failed save in the notice.
    fn record_shortcut(&self, spec: &str) {
        let Some(window) = self.existing() else {
            return;
        };
        let target = self.recording.get();
        window.invoke_stop_recording();
        self.hub.refresh_from_disk();
        let outcome = apply_shortcut(
            target,
            spec,
            &self.hub.current(),
            &*self.try_shortcut,
            |change| self.hub.update(change),
        );
        let error = match outcome {
            ShortcutOutcome::Applied => {
                self.refusals[target.index()].set(None);
                SharedString::new()
            }
            ShortcutOutcome::Refused(reason) => {
                self.refusals[target.index()].set(Some(reason));
                refusal_text(reason).into()
            }
            ShortcutOutcome::NotSaved(e) => {
                self.refusals[target.index()].set(None);
                window.set_notice(save_error_text(&e).into());
                SharedString::new()
            }
        };
        match target {
            ShortcutFor::Pocket => window.set_shortcut_error(error),
            ShortcutFor::Clipboard => window.set_clip_shortcut_error(error),
            ShortcutFor::ScreenText => window.set_screen_shortcut_error(error),
        }
        self.show_settings();
    }

    /// Applies `change` to the settings in effect and saves it, unless it
    /// changes nothing (a refused change included), so an unchanged click
    /// never replaces the file. A save error shows in the notice. Either way
    /// the controls then show the settings in effect.
    fn apply(&self, change: impl Fn(&mut Settings)) {
        self.hub.refresh_from_disk();
        let mut changed = self.hub.current();
        change(&mut changed);
        if changed != self.hub.current()
            && let Err(e) = self.hub.update(&change)
        {
            warn!("cannot save settings: {e}");
            if let Some(window) = self.existing() {
                window.set_notice(save_error_text(&e).into());
            }
        }
        self.show_settings();
    }

    /// Sets every control from the settings in effect, and the window's
    /// look, title bar included, from the Appearance setting: the window
    /// stays open while it changes, so it restyles at once.
    /// (`appearance::current` is already the new one: main's hub listener,
    /// which sets it, comes first.)
    fn show_settings(&self) {
        let Some(window) = self.existing() else {
            return;
        };
        let settings = self.hub.current();
        appearance::apply(&window.global::<Theme>());
        show_title_bar(&window);
        self.show_page_names(&window);
        self.show_refusals(&window);
        let names: Vec<SharedString> = language_names().into_iter().map(Into::into).collect();
        window.set_language_names(ModelRc::from(names.as_slice()));
        window.set_language(language_index(&settings.language));
        window.set_appearance(choice_index(&APPEARANCES, settings.appearance));
        window.set_theme(choice_index(&ThemeName::ALL, settings.theme));
        let icons = window.global::<Icons>();
        let rows: Vec<ActionRow> = settings
            .action_rows()
            .into_iter()
            .map(|(action, shown)| ActionRow {
                icon: action_icon(&icons, action),
                label: action.label().into(),
                shown,
            })
            .collect();
        let shown = rows.iter().filter(|r| r.shown).count();
        set_rows(&self.actions, rows);
        window.set_shown_actions(i32::try_from(shown).unwrap_or(0));
        window.set_wheel_layout(choice_index(&LAYOUTS, settings.layout));
        window.set_trigger(choice_index(&TRIGGERS, settings.trigger));
        window.set_shake_to_open(settings.shake_to_open);
        window.set_path_format(choice_index(&PATH_FORMATS, settings.copy_path_format));
        let terminal = terminal_index(&self.terminals.borrow(), settings.terminal.as_deref());
        window.set_terminal(i32::try_from(terminal).unwrap_or(0));
        self.show_folders(&window, &settings);
        let hold = settings.move_hold_ms;
        window.set_hold(hold_text(hold).into());
        window.set_hold_can_decrease(hold > MIN_MOVE_HOLD_MS);
        window.set_hold_can_increase(hold < MAX_MOVE_HOLD_MS);
        let symbols = |spec: &str| shortcut_text(spec).unwrap_or_else(|| spec.to_owned());
        window.set_shortcut(symbols(&settings.pocket_shortcut).into());
        window.set_remove_after_drop(settings.pocket_remove_after_drop);
        window.set_keep_copies(settings.pocket_keep_copies);
        window.set_pocket_view(choice_index(&PocketView::ALL, settings.pocket_view));
        self.show_island(&window, &settings);
        window.set_clip_history(settings.clipboard_history);
        window.set_shots_on(settings.screenshots);
        window.set_shot_card_on(settings.screenshot_card);
        window.set_shot_card_secs(card_secs_text(settings.screenshot_card_secs).into());
        window.set_shot_card_can_decrease(settings.screenshot_card_secs > CARD_SECS_MIN);
        window.set_shot_card_can_increase(settings.screenshot_card_secs < CARD_SECS_MAX);
        self.show_shots();
        window.set_awake_screen_off(settings.keep_awake_screen_off);
        self.show_awake(&window, &settings);
        window.set_check_automatically(settings.check_for_updates);
        let closed: Vec<bool> = pages(true)
            .into_iter()
            .map(|page| settings.closed_how_to.iter().any(|k| k == page.key()))
            .collect();
        window.set_how_to_closed(ModelRc::from(closed.as_slice()));
        window.set_clip_shortcut(symbols(&settings.clipboard_shortcut).into());
        window.set_screen_shortcut(symbols(&settings.screen_text_shortcut).into());
    }

    /// Shows the Island page's rows, offered where the virtual
    /// island can be chosen at the island's home. The other island is named
    /// by where it sits there; GNOME's top bar room counts once the
    /// extension has kept it, as the virtual island gives it back.
    fn show_island(&self, window: &SettingsWindow, settings: &Settings) {
        let screens = IslandScreens::of(&*self.platform);
        let home = screens.primary;
        window.set_island_offered(home.is_some_and(|h| virtual_offered(&h, screens.supported)));
        window.set_island_notch(home.is_some_and(|h| notch_style_home(&h)));
        window.set_island_jobs(settings.island_jobs);
        if let Some(home) = home {
            let gnome_slot = home.slot.is_some() || self.platform.island_slot_seen();
            window.set_classic_label(classic_label(&home, gnome_slot).into());
        }
        window.set_island_virtual(settings.island_mode == IslandMode::Virtual);
        window.set_island_shape(choice_index(&IslandShape::ALL, settings.island_shape));
        window.set_island_screens_shown(screens_row_shown(
            cfg!(target_os = "macos"),
            &self.platform.island_homes(),
        ));
        window.set_island_screens(choice_index(&ScreensChoice::ALL, settings.island_screens));
        // A free spot has no segment chosen.
        window.set_island_place(
            match settings.island_spot(screens.key(settings).as_deref()) {
                IslandSpot::Side(place) => choice_index(&IslandPlace::ALL, place),
                IslandSpot::Free(_) => -1,
            },
        );
        window.set_island_each_screen(settings.island_place_each_screen);
        window.set_island_glass(i32::try_from(settings.island_glass).unwrap_or(0));
        window.set_island_shimmer(choice_index(&ShimmerStyle::ALL, settings.island_shimmer));
        window.set_island_shimmer_every(choice_index(
            &ShimmerEvery::ALL,
            settings.island_shimmer_every,
        ));
        window.set_island_shimmer_needs_items(settings.island_shimmer_needs_items);
        window.set_island_follow_reduce(settings.island_reduce_motion);
        window.set_island_reduce_motion(motion_reduced(
            settings.island_reduce_motion,
            self.platform.reduce_motion(),
        ));
    }

    /// Shows Keep Awake's times, the time Add adds and what the tile
    /// starts, in the language now in use.
    fn show_awake(&self, window: &SettingsWindow, settings: &Settings) {
        let times = &settings.keep_awake_times;
        let labels: Vec<SharedString> = times
            .iter()
            .map(|&m| duration_text(u64::from(m)).into())
            .collect();
        window.set_awake_times(ModelRc::from(labels.as_slice()));
        window.set_awake_times_full(times.len() >= MAX_TIMES);
        window.set_awake_times_usual(times.as_slice() == DEFAULT_TIMES);
        let new = self.awake_new.get();
        window.set_awake_new(duration_text(u64::from(new)).into());
        window.set_awake_new_can_decrease(new > MIN_TIME);
        window.set_awake_new_can_increase(new < MAX_TIME);
        window.set_awake_can_add(can_add_awake_time(settings, new));
        let names: Vec<SharedString> = std::iter::once(tr("Until stopped"))
            .chain(times.iter().map(|&m| duration_text(u64::from(m))))
            .map(Into::into)
            .collect();
        window.set_awake_start_names(ModelRc::from(names.as_slice()));
        window.set_awake_start(awake_start_index(settings));
    }

    /// Writes the sidebar's page names again in the language now in use.
    fn show_page_names(&self, window: &SettingsWindow) {
        let model = window.get_pages();
        for (i, page) in pages(self.screen_text_supported).into_iter().enumerate() {
            let label = page.label();
            if let Some(mut item) = model.row_data(i)
                && item.label != label.as_str()
            {
                item.label = label.into();
                model.set_row_data(i, item);
            }
        }
    }

    /// Writes the reasons shown under the shortcut fields again in the
    /// language now in use. A field the window has cleared (it does, as a
    /// recording starts) stays clear.
    fn show_refusals(&self, window: &SettingsWindow) {
        let texts =
            |shown: SharedString, target: ShortcutFor| match self.refusals[target.index()].get() {
                Some(reason) if !shown.is_empty() => SharedString::from(refusal_text(reason)),
                _ => shown,
            };
        window.set_shortcut_error(texts(window.get_shortcut_error(), ShortcutFor::Pocket));
        window.set_clip_shortcut_error(texts(
            window.get_clip_shortcut_error(),
            ShortcutFor::Clipboard,
        ));
        window.set_screen_shortcut_error(texts(
            window.get_screen_shortcut_error(),
            ShortcutFor::ScreenText,
        ));
    }

    /// Lists the pinned folders (a missing one too, dimmed, so it can be
    /// unpinned) and the recent ones the ring would show now.
    fn show_folders(&self, window: &SettingsWindow, settings: &Settings) {
        let pinned = &settings.pinned_folders;
        let recent: Vec<PathBuf> =
            ring_destinations(self.recent.borrow().items(), pinned, folder_exists)
                .into_iter()
                .filter(|d| !d.pinned)
                .map(|d| d.path)
                .collect();
        let pinned_rows = pinned
            .iter()
            .map(|p| self.folder_row(p, folder_exists(p)))
            .collect();
        let recent_rows = recent.iter().map(|p| self.folder_row(p, true)).collect();
        self.folder_icons
            .borrow_mut()
            .retain(|p, _| pinned.contains(p) || recent.contains(p));
        set_rows(&self.pinned, pinned_rows);
        set_rows(&self.recent_rows, recent_rows);
        *self.recent_paths.borrow_mut() = recent;
        window.set_recent_history(!self.recent.borrow().items().is_empty());
        window.set_pinned_full(pinned.len() >= MAX_PINNED);
    }

    fn folder_row(&self, folder: &Path, exists: bool) -> FolderRow {
        let icon = if exists {
            self.folder_icon(folder)
        } else {
            None
        };
        folder_row(folder, exists, icon, self.home.as_deref())
    }

    /// The Finder icon of `folder`, fetched once and then kept.
    fn folder_icon(&self, folder: &Path) -> Option<Image> {
        if let Some(icon) = self.folder_icons.borrow().get(folder) {
            return icon.clone();
        }
        let icon = self
            .platform
            .file_icon(folder, FOLDER_ICON_PX)
            .as_ref()
            .and_then(to_image);
        self.folder_icons
            .borrow_mut()
            .insert(folder.to_path_buf(), icon.clone());
        icon
    }

    /// Lists the terminals installed now in the Terminal menu. The menu
    /// gets a new model only when the list changed, which it rarely does.
    fn load_terminals(&self, window: &SettingsWindow) {
        let terminals = self.platform.terminals();
        let names: Vec<SharedString> = terminals.iter().map(|t| t.name.as_str().into()).collect();
        if !window.get_terminals().iter().eq(names.iter().cloned()) {
            window.set_terminals(ModelRc::new(VecModel::from(names)));
        }
        *self.terminals.borrow_mut() = terminals;
    }

    fn show_notice(&self) {
        let Some(window) = self.existing() else {
            return;
        };
        let notice = self.hub.load_error().map(|e| notice_text(&e));
        window.set_notice(notice.unwrap_or_default().into());
    }

    /// Opens the window on the page it was last on (General at first), or
    /// brings it forward when it is open already, and gives it the keyboard.
    /// A new window opens centred on the screen under the pointer.
    pub fn open(&self) {
        let window = self.window();
        let was_open = self.open.replace(true);
        // Pick up hand edits of the settings file.
        self.hub.refresh_from_disk();
        self.show_notice();
        if !was_open {
            for refusal in &self.refusals {
                refusal.set(None);
            }
            window.set_shortcut_error(SharedString::new());
            window.set_clip_shortcut_error(SharedString::new());
            window.set_screen_shortcut_error(SharedString::new());
        }
        self.load_terminals(&window);
        // Also lists the recent folders as they are now.
        self.show_settings();
        show_menu_colors(&*self.platform, &window.global::<Theme>());
        if !self.placed.replace(true) {
            let screens = self.platform.screens();
            if let Some(screen) = screen_for(self.platform.sample_input().cursor, &screens) {
                let (x, y) = centred_on(screen, WIDTH, HEIGHT);
                window
                    .window()
                    .set_position(LogicalPosition::new(x as f32, y as f32));
            }
        }
        // vento runs as an accessory app: bring it forward so the window
        // comes to the front and takes the keyboard.
        self.platform.activate_app();
        if let Err(e) = window.show() {
            warn!("cannot show the settings window: {e}");
            self.open.set(false);
            self.platform.deactivate_app();
            self.window.release_later();
            return;
        }
        // A minimised window comes back too.
        window.window().with_winit_window(|w| {
            w.set_minimized(false);
            w.focus_window();
        });
        // A new window gets its native window, and so its title bar, at the
        // end of this turn of the event loop.
        let this = self.this.clone();
        self.window.when_native(move || {
            if let Some(window) = this.upgrade().and_then(|c| c.existing()) {
                show_title_bar(&window);
            }
        });
        // Opened on the Screenshots page: it reads the folder now.
        if let Some(page) = choice(&pages(self.screen_text_supported), window.get_page()) {
            self.page_shown(page.id());
        }
        debug!("settings window open");
    }

    /// Opens the window on `page`, or turns the open window to it.
    pub fn open_on(&self, page: Page) {
        self.page.set(page);
        if let Some(window) = self.existing() {
            window.set_page(choice_index(&pages(self.screen_text_supported), page));
        }
        self.open();
    }

    /// Hides the window (a recording in progress ends without a change),
    /// remembers its page for the next open, and hands focus back to the
    /// app that had it on the next turn of the event loop, unless the window
    /// is open again by then or another vento window is open (it has the
    /// focus, or is about to).
    pub fn close(&self) {
        if !self.open.replace(false) {
            return;
        }
        self.shots_touched.set(false);
        let window = self.existing();
        close_with(
            self.is_recording(),
            || {
                if let Some(window) = &window {
                    window.invoke_stop_recording();
                }
            },
            || self.platform.restore_app_menu(),
            || {
                let Some(window) = &window else { return };
                let pages = pages(self.screen_text_supported);
                if let Some(page) = choice(&pages, window.get_page()) {
                    self.page.set(page);
                }
                if let Err(e) = window.hide() {
                    warn!("cannot hide the settings window: {e}");
                }
            },
        );
        self.window.release_later();
        let this = self.this.clone();
        Timer::single_shot(Duration::ZERO, move || {
            if let Some(controller) = this.upgrade()
                && hands_focus_back(controller.is_open(), controller.other_window_open())
            {
                controller.platform.deactivate_app();
            }
        });
        debug!("settings window closed");
    }

    pub fn is_open(&self) -> bool {
        self.open.get()
    }
}

/// What an event of the window says about the user turning to it.
#[derive(Debug, PartialEq)]
pub(crate) enum Turn {
    /// A click in the window: the user turned to it.
    Now,
    /// The window became key. Whether the user turned to it shows on the
    /// next turn of the event loop: an activation that brings another vento
    /// window forward can make this one key on the way.
    IfStillKey,
    /// Neither.
    No,
}

/// What `event` says about the user turning to the window.
pub(crate) fn turn(event: &WindowEvent) -> Turn {
    match event {
        WindowEvent::MouseInput {
            state: ElementState::Pressed,
            ..
        } => Turn::Now,
        WindowEvent::Focused(true) => Turn::IfStillKey,
        _ => Turn::No,
    }
}

/// Whether the closed window hands focus back to the app that had it:
/// not when it is open again (`reopened`), nor while another vento window
/// is open (`other_window_open`), which has the focus or is taking it.
pub(crate) fn hands_focus_back(reopened: bool, other_window_open: bool) -> bool {
    !reopened && !other_window_open
}

/// Gives the native title bar of `window` (the Settings or the Welcome
/// window) the Appearance setting, as
/// [`appearance::title_bar_theme`] says: the platform draws it, so the
/// window's `Theme` alone leaves it with the system's look. Does nothing
/// before the window has its native window.
pub(crate) fn show_title_bar<T>(window: &T)
where
    T: ComponentHandle,
    for<'a> Theme<'a>: slint::Global<'a, T>,
{
    let theme =
        appearance::title_bar_theme(appearance::current(), window.global::<Theme>().get_dark());
    window.window().with_winit_window(|w| w.set_theme(theme));
}

/// Closes the window: `stop_recording` ends a recording in progress (when
/// `recording`), `restore_app_menu` brings the menu bar back whatever
/// happened to the recording, and `hide` hides the window, in that order.
fn close_with(
    recording: bool,
    stop_recording: impl FnOnce(),
    restore_app_menu: impl FnOnce(),
    hide: impl FnOnce(),
) {
    if recording {
        stop_recording();
    }
    restore_app_menu();
    hide();
}

/// The row of a pinned or recent folder: its name, where it is (`home`
/// written `~`), its `icon`, and whether it is missing (`!exists`).
pub(crate) fn folder_row(
    folder: &Path,
    exists: bool,
    icon: Option<Image>,
    home: Option<&Path>,
) -> FolderRow {
    FolderRow {
        has_icon: icon.is_some(),
        icon: icon.unwrap_or_default(),
        name: display_name(folder).into(),
        place: folder
            .parent()
            .map(|p| display_path(p, home))
            .unwrap_or_default()
            .into(),
        missing: !exists,
    }
}

/// Opens `url` in the default browser. The opener is waited for on a
/// thread of its own: unwaited it would stay a zombie, and waiting here
/// would stall the window.
fn open_link(url: &'static str) {
    #[cfg(target_os = "macos")]
    const OPENER: &[&str] = &["open"];
    #[cfg(target_os = "linux")]
    const OPENER: &[&str] = &["xdg-open"];
    // Unlike `explorer`, it exits 0 once the browser has the link.
    #[cfg(windows)]
    const OPENER: &[&str] = &["rundll32", "url.dll,FileProtocolHandler"];
    let opener = std::thread::Builder::new()
        .name("open-link".into())
        .spawn(
            move || match Command::new(OPENER[0]).args(&OPENER[1..]).arg(url).status() {
                Ok(status) if status.success() => {}
                Ok(status) => warn!("{} {url} failed: {status}", OPENER[0]),
                Err(e) => warn!("cannot open {url}: {e}"),
            },
        );
    if let Err(e) = opener {
        warn!("cannot start opening {url}: {e}");
    }
}

/// The top-left corner that centres a `w` × `h` window on `screen`; a
/// window larger than the screen starts at its top-left corner.
pub(crate) fn centred_on(screen: &Rect, w: f64, h: f64) -> (f64, f64) {
    (
        screen.x + ((screen.w - w) / 2.0).max(0.0),
        screen.y + ((screen.h - h) / 2.0).max(0.0),
    )
}

/// The notice for a settings file that could not be loaded, given why: a
/// parse error names its line, a read error says why in Vento's own words
/// for the common kinds.
pub(crate) fn notice_text(error: &SettingsError) -> String {
    match error {
        SettingsError::Parse {
            line: Some(line),
            message,
        } => fill(
            &tr(
                "Your settings file has an error on line {line}: {message}; changing a setting here will replace it",
            ),
            &[("line", &line.to_string()), ("message", message)],
        ),
        SettingsError::Parse {
            line: None,
            message,
        } => unreadable_notice(message),
        SettingsError::Read(e) => unreadable_notice(&io_reason(e)),
    }
}

/// The notice for a settings file that can't be read, for `why`.
fn unreadable_notice(why: &str) -> String {
    fill(
        &tr("Your settings file can't be read ({error}); changing a setting here will replace it"),
        &[("error", why)],
    )
}

/// The notice for a change that could not be saved.
fn save_error_text(error: &io::Error) -> String {
    fill(
        &tr("Couldn't save settings: {error}"),
        &[("error", &io_reason(error))],
    )
}

/// The Move page's hold delay, in the interface language: `"400 ms"`.
fn hold_text(ms: u32) -> String {
    fill(&tr("{ms} ms"), &[("ms", &ms.to_string())])
}

/// The text shown under a shortcut field for the refusal `reason` (one of
/// the English texts a refusal carries), in the interface language.
fn refusal_text(reason: &str) -> String {
    match reason {
        NOT_A_SHORTCUT => tr("Use a modifier with a letter or digit"),
        RESERVED_SHORTCUT => tr("macOS uses this shortcut"),
        UNUSABLE_SHORTCUT => tr("This shortcut can't be used"),
        "The Pocket uses this shortcut" => tr("The Pocket uses this shortcut"),
        "The Clipboard uses this shortcut" => tr("The Clipboard uses this shortcut"),
        "Copy from screen uses this shortcut" => tr("Copy from screen uses this shortcut"),
        other => other.to_owned(),
    }
}

/// The choice at index `i` of a segmented control; `None` out of range.
pub(crate) fn choice<T: Copy>(choices: &[T], i: i32) -> Option<T> {
    usize::try_from(i)
        .ok()
        .and_then(|i| choices.get(i).copied())
}

/// The Language drop-down's items: Automatic, then each language under its
/// own name, whatever the language in use.
pub(crate) fn language_names() -> Vec<String> {
    std::iter::once(tr("Automatic (system language)"))
        .chain(LANGUAGES.iter().map(|l| l.name.to_owned()))
        .collect()
}

/// The `language` setting for the drop-down's item `i`: "auto" for the
/// first, then the code of each language. An item out of range is "auto".
pub(crate) fn language_setting(i: i32) -> String {
    usize::try_from(i)
        .ok()
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| LANGUAGES.get(i))
        .map_or("auto", |l| l.code)
        .to_owned()
}

/// The drop-down's item for the `language` setting `setting`. A value that
/// names no language acts as Automatic, so it shows as that.
pub(crate) fn language_index(setting: &str) -> i32 {
    lookup(setting)
        .and_then(|l| LANGUAGES.iter().position(|each| each == l))
        .and_then(|i| i32::try_from(i + 1).ok())
        .unwrap_or(0)
}

/// Where `value` is among a segmented control's choices (0 if it is not).
pub(crate) fn choice_index<T: PartialEq>(choices: &[T], value: T) -> i32 {
    choices
        .iter()
        .position(|c| *c == value)
        .and_then(|i| i32::try_from(i).ok())
        .unwrap_or(0)
}

/// The Terminal menu item for the terminal setting `id`: the first item
/// when it is unset or not installed.
pub(crate) fn terminal_index(terminals: &[TerminalApp], id: Option<&str>) -> usize {
    id.and_then(|id| terminals.iter().position(|t| t.id == id))
        .unwrap_or(0)
}

/// Shows or hides the action in row `index` of the Wheel page. Hiding the
/// last action shown is refused and changes nothing. Returns `false` when
/// turning an action on was refused because the wheel already holds
/// [`MAX_ACTIONS`] (the page then says so); `true` otherwise, a refused hide
/// included.
fn show_action(settings: &mut Settings, index: usize, on: bool) -> bool {
    let mut rows = settings.action_rows();
    let Some(row) = rows.get_mut(index) else {
        return true;
    };
    let was_on = std::mem::replace(&mut row.1, on);
    let full = on && !was_on && settings.actions.len() >= MAX_ACTIONS;
    if full {
        return false;
    }
    settings.set_action_rows(&rows);
    true
}

/// Moves the Wheel page's row `from` to place `to` (clamped to the last).
fn move_action(settings: &mut Settings, from: usize, to: usize) {
    let mut rows = settings.action_rows();
    move_row(&mut rows, from, to);
    settings.set_action_rows(&rows);
}

/// Pins `folder` at the end of the pinned list, unless it is pinned
/// already or the list is full.
pub(crate) fn pin_folder(settings: &mut Settings, folder: &Path) {
    let pinned = &mut settings.pinned_folders;
    if pinned.len() < MAX_PINNED && !pinned.iter().any(|p| p == folder) {
        pinned.push(folder.to_path_buf());
    }
}

/// Unpins the folder in row `index` of the pinned list.
pub(crate) fn unpin_folder(settings: &mut Settings, index: usize) {
    if index < settings.pinned_folders.len() {
        settings.pinned_folders.remove(index);
    }
}

/// The time the Keep Awake page's Add offers first, in minutes.
const NEW_AWAKE_TIME: u32 = 45;

/// Whether `minutes` can join Keep Awake's times: it is not one of them
/// and there is room.
fn can_add_awake_time(settings: &Settings, minutes: u32) -> bool {
    settings.keep_awake_times.len() < MAX_TIMES && !settings.keep_awake_times.contains(&minutes)
}

/// Adds `minutes` to Keep Awake's times, in its place, when it can join.
fn add_awake_time(settings: &mut Settings, minutes: u32) {
    if can_add_awake_time(settings, minutes) {
        settings.keep_awake_times.push(minutes);
        settings.keep_awake_times = tidy_times(&settings.keep_awake_times);
    }
}

/// Takes the time in row `index` off Keep Awake's times; a tile that
/// started it starts until stopped instead.
fn remove_awake_time(settings: &mut Settings, index: usize) {
    if index < settings.keep_awake_times.len() {
        let minutes = settings.keep_awake_times.remove(index);
        if settings.keep_awake_start == minutes {
            settings.keep_awake_start = 0;
        }
    }
}

/// Puts back the usual times; a tile starting a time no longer among them
/// starts until stopped instead.
fn restore_awake_times(settings: &mut Settings) {
    settings.keep_awake_times = DEFAULT_TIMES.to_vec();
    if !settings
        .keep_awake_times
        .contains(&settings.keep_awake_start)
    {
        settings.keep_awake_start = 0;
    }
}

/// Makes the tile start item `i` of the page's menu: until stopped, then
/// each time.
fn choose_awake_start(settings: &mut Settings, i: i32) {
    let Ok(i) = usize::try_from(i) else { return };
    if i == 0 {
        settings.keep_awake_start = 0;
    } else if let Some(&minutes) = settings.keep_awake_times.get(i - 1) {
        settings.keep_awake_start = minutes;
    }
}

/// Where what the tile starts is in the page's menu.
fn awake_start_index(settings: &Settings) -> i32 {
    settings
        .keep_awake_times
        .iter()
        .position(|&m| m == settings.keep_awake_start)
        .map_or(0, |i| i32::try_from(i + 1).unwrap_or(0))
}

/// The island's homes as the platform has them: every screen's, the
/// primary one, and whether the virtual island can be placed.
struct IslandScreens {
    homes: Vec<IslandHome>,
    primary: Option<IslandHome>,
    supported: bool,
}

impl IslandScreens {
    fn of(platform: &dyn Platform) -> Self {
        Self {
            homes: platform.island_homes(),
            primary: platform.pocket_home(),
            supported: platform.virtual_island_supported(),
        }
    }

    /// The key of the screen the island is on with `settings`, found as
    /// the island finds it: the screen whose place the Place row shows and
    /// sets. A screen in the settings that is gone gives the primary's.
    fn key(&self, settings: &Settings) -> Option<String> {
        island_screen_key(
            settings.island_mode,
            &self.homes,
            settings.island_screen.as_deref(),
            self.primary,
            self.supported,
        )
    }
}

/// Whether the Island page offers the Screens row: on a Mac with a notch
/// screen, the one island that follows or repeats; nowhere else.
fn screens_row_shown(macos: bool, homes: &[IslandHome]) -> bool {
    macos && crate::pocket::has_real_notch(homes)
}

/// Whether the island at `home` is notch-style (a Mac notch, or the room
/// GNOME's top bar keeps): it shows jobs and shimmers on its wings, so the
/// Island page offers those rows, also under the Island menu where the
/// other island is chosen.
fn notch_style_home(home: &IslandHome) -> bool {
    home.notch.is_some() || home.slot.is_some()
}

/// What the Island menu calls the island that is not the virtual one, by
/// where it sits at `home`: by the taskbar's clock (Windows), in the top
/// bar where GNOME's keeps room for it (`gnome_slot`), or else a pill at
/// the top of the screen.
pub(crate) fn classic_label(home: &IslandHome, gnome_slot: bool) -> String {
    if home.tray_corner.is_some() {
        tr("By the clock")
    } else if gnome_slot {
        tr("In the top bar")
    } else {
        tr("Plain pill")
    }
}

/// Sets the Glass level the slider or a preset asks for, `v` percent, kept
/// within its bounds and on a step.
fn apply_glass(settings: &mut Settings, v: u32) {
    settings.island_glass = clamp_glass(v);
}

/// Moves the hold delay `steps` steps up (or down, when negative), within
/// its bounds.
fn step_hold(settings: &mut Settings, steps: i32) {
    let ms = i64::from(settings.move_hold_ms) + i64::from(steps) * i64::from(MOVE_HOLD_STEP_MS);
    let ms = ms.clamp(i64::from(MIN_MOVE_HOLD_MS), i64::from(MAX_MOVE_HOLD_MS));
    settings.move_hold_ms = u32::try_from(ms).unwrap_or(settings.move_hold_ms);
}

/// Moves the time the screenshot card stays `steps` seconds up (or down,
/// when negative), within its bounds.
fn step_card_secs(settings: &mut Settings, steps: i32) {
    let secs = i64::from(settings.screenshot_card_secs) + i64::from(steps);
    let secs = secs.clamp(i64::from(CARD_SECS_MIN), i64::from(CARD_SECS_MAX));
    settings.screenshot_card_secs = u32::try_from(secs).unwrap_or(settings.screenshot_card_secs);
}

/// The Screenshots page's card time, in the interface language: `"4 s"`.
fn card_secs_text(secs: u32) -> String {
    fill(&tr("{n} s"), &[("n", &secs.to_string())])
}

/// What a key pressed while recording a shortcut means.
#[derive(Debug, PartialEq)]
enum KeyPress {
    /// Esc: the recording ends without a change.
    Cancel,
    /// A modifier key: keep listening.
    Modifier,
    /// Any other key, with the modifiers held, as a shortcut spec (see
    /// [`parse_shortcut`]). A key that is not an ASCII letter or digit
    /// gives a spec that does not parse.
    Combo(String),
}

/// What pressing `key` with `modifiers` held means to the recorder. The key
/// is taken by its place on the keyboard, as the hot key is registered,
/// so Option, which changes the character typed, does not change it.
fn key_press(modifiers: ModifiersState, key: PhysicalKey) -> KeyPress {
    let code = match key {
        PhysicalKey::Code(KeyCode::Escape) => return KeyPress::Cancel,
        PhysicalKey::Code(
            KeyCode::ShiftLeft
            | KeyCode::ShiftRight
            | KeyCode::ControlLeft
            | KeyCode::ControlRight
            | KeyCode::AltLeft
            | KeyCode::AltRight
            | KeyCode::SuperLeft
            | KeyCode::SuperRight
            | KeyCode::Meta
            | KeyCode::Hyper
            | KeyCode::Fn
            | KeyCode::FnLock
            | KeyCode::CapsLock,
        ) => return KeyPress::Modifier,
        PhysicalKey::Code(code) => Some(code),
        PhysicalKey::Unidentified(_) => None,
    };
    let mut parts: Vec<String> = [
        (modifiers.control_key(), "ctrl"),
        (modifiers.alt_key(), "alt"),
        (modifiers.shift_key(), "shift"),
        (modifiers.super_key(), "cmd"),
    ]
    .into_iter()
    .filter(|(held, _)| *held)
    .map(|(_, name)| name.to_owned())
    .collect();
    // "?" stands for a key a shortcut cannot use.
    parts.push(code.and_then(key_char).unwrap_or('?').to_string());
    KeyPress::Combo(parts.join("+"))
}

/// The lower-case letter or the digit of a letter or digit key.
fn key_char(code: KeyCode) -> Option<char> {
    const KEYS: [(KeyCode, char); 36] = [
        (KeyCode::KeyA, 'a'),
        (KeyCode::KeyB, 'b'),
        (KeyCode::KeyC, 'c'),
        (KeyCode::KeyD, 'd'),
        (KeyCode::KeyE, 'e'),
        (KeyCode::KeyF, 'f'),
        (KeyCode::KeyG, 'g'),
        (KeyCode::KeyH, 'h'),
        (KeyCode::KeyI, 'i'),
        (KeyCode::KeyJ, 'j'),
        (KeyCode::KeyK, 'k'),
        (KeyCode::KeyL, 'l'),
        (KeyCode::KeyM, 'm'),
        (KeyCode::KeyN, 'n'),
        (KeyCode::KeyO, 'o'),
        (KeyCode::KeyP, 'p'),
        (KeyCode::KeyQ, 'q'),
        (KeyCode::KeyR, 'r'),
        (KeyCode::KeyS, 's'),
        (KeyCode::KeyT, 't'),
        (KeyCode::KeyU, 'u'),
        (KeyCode::KeyV, 'v'),
        (KeyCode::KeyW, 'w'),
        (KeyCode::KeyX, 'x'),
        (KeyCode::KeyY, 'y'),
        (KeyCode::KeyZ, 'z'),
        (KeyCode::Digit0, '0'),
        (KeyCode::Digit1, '1'),
        (KeyCode::Digit2, '2'),
        (KeyCode::Digit3, '3'),
        (KeyCode::Digit4, '4'),
        (KeyCode::Digit5, '5'),
        (KeyCode::Digit6, '6'),
        (KeyCode::Digit7, '7'),
        (KeyCode::Digit8, '8'),
        (KeyCode::Digit9, '9'),
    ];
    KEYS.iter().find(|(k, _)| *k == code).map(|(_, c)| *c)
}

/// How the platform writes the shortcut `spec`: symbols (`⌃⌥P`) on a Mac,
/// GNOME's words (`Ctrl+Alt+P`) elsewhere. `None` when it does not parse.
pub(crate) fn shortcut_text(spec: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    return vento_core::settings::shortcut_symbols(spec);
    #[cfg(not(target_os = "macos"))]
    return vento_core::settings::shortcut_label(spec);
}

/// Why the recorded shortcut `spec` is refused before trying to register
/// it, or `None` when it may be tried. Shift alone only types a capital, so
/// it is not a modifier for this. The ones macOS keeps for itself are
/// refused on a Mac; elsewhere one the desktop keeps fails to register,
/// which says so. The same keys as either of the shortcuts
/// `target` is not, as `saved` holds them, are refused too, even while one is
/// not registered.
fn shortcut_refusal(spec: &str, target: ShortcutFor, saved: &Settings) -> Option<&'static str> {
    let shift_only = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let keys = parse_shortcut(spec);
    match keys {
        None => Some(NOT_A_SHORTCUT),
        Some((m, _)) if m == shift_only => Some(NOT_A_SHORTCUT),
        Some(_) if cfg!(target_os = "macos") && is_reserved_shortcut(spec) => {
            Some(RESERVED_SHORTCUT)
        }
        Some(_) => target
            .others()
            .into_iter()
            .find(|other| keys == parse_shortcut(other.saved(saved)))
            .map(ShortcutFor::in_use),
    }
}

/// How applying a recorded shortcut ended.
#[derive(Debug)]
enum ShortcutOutcome {
    /// It is registered and saved (or was the one saved already).
    Applied,
    /// It was refused, for the reason shown under the field; the old one is
    /// registered again and stays saved.
    Refused(&'static str),
    /// It could not be saved; the old one is registered again.
    NotSaved(io::Error),
}

/// Applies the recorded shortcut `spec` as `target`'s, in place of the one
/// `saved` holds: refuses one that is invalid, reserved or another
/// shortcut's without trying it; otherwise registers it with `register`
/// (which frees the old key first) and saves it with `save` (given the
/// change to make) only once that worked, and only if it differs from the
/// old one. When registering or saving fails, the old one is registered
/// again. The raw reason a registration failed only goes to the log.
fn apply_shortcut(
    target: ShortcutFor,
    spec: &str,
    saved: &Settings,
    register: &dyn Fn(ShortcutFor, &str) -> Result<(), String>,
    save: impl FnOnce(&dyn Fn(&mut Settings)) -> io::Result<()>,
) -> ShortcutOutcome {
    let old = target.saved(saved);
    let restore = || {
        if let Err(e) = register(target, old) {
            warn!("{target:?} shortcut {old:?} unavailable: {e}");
        }
    };
    if let Some(reason) = shortcut_refusal(spec, target, saved) {
        debug!("shortcut {spec:?} refused: {reason}");
        return ShortcutOutcome::Refused(reason);
    }
    if let Err(reason) = register(target, spec) {
        warn!("{target:?} shortcut {spec:?} refused: {reason}");
        restore();
        return ShortcutOutcome::Refused(UNUSABLE_SHORTCUT);
    }
    if spec != old
        && let Err(e) = save(&|s: &mut Settings| target.save_to(s, spec))
    {
        warn!("cannot save settings: {e}");
        restore();
        return ShortcutOutcome::NotSaved(e);
    }
    ShortcutOutcome::Applied
}

#[cfg(test)]
mod tests {
    use super::*;
    use vento_core::i18n::with_language;
    use vento_core::settings::ScreenPlace;
    use vento_platform::TrayCorner;

    #[test]
    fn page_keys_round_trip() {
        for page in pages(true) {
            assert_eq!(Page::from_key(page.key()), Some(page), "{page:?}");
        }
        assert_eq!(Page::from_key("nothing"), None);
        assert_eq!(Page::from_key(""), None);
    }

    #[test]
    fn the_language_picker_maps_to_the_setting_and_back() {
        // Automatic first, then each language in the order Vento lists them.
        assert_eq!(language_names().len(), LANGUAGES.len() + 1);
        assert_eq!(&language_names()[1..3], ["English", "العربية"]);
        assert_eq!(language_setting(0), "auto");
        assert_eq!(language_setting(1), "en");
        assert_eq!(language_setting(2), "ar");
        assert_eq!(language_setting(7), "pt_BR");
        assert_eq!(language_setting(LANGUAGES.len() as i32 + 1), "auto");
        assert_eq!(language_setting(-1), "auto");
        for (setting, index) in [
            ("auto", 0),
            ("en", 1),
            ("ar", 2),
            ("AR", 2),
            ("ar-LY", 2),
            ("pt", 6),
            ("pt-BR", 7),
        ] {
            assert_eq!(language_index(setting), index, "{setting}");
        }
        // A value Vento has no language for acts as Automatic.
        assert_eq!(language_index("xx"), 0);
        for i in 0..=LANGUAGES.len() as i32 {
            assert_eq!(language_index(&language_setting(i)), i);
        }
    }

    #[test]
    fn segmented_choices_map_both_ways() {
        assert_eq!(choice(&TRIGGERS, 3), Some(Modifier::Meta));
        assert_eq!(choice(&TRIGGERS, 4), None);
        assert_eq!(choice(&TRIGGERS, -1), None);
        assert_eq!(choice_index(&TRIGGERS, Modifier::Alt), 1);
        assert_eq!(choice_index(&LAYOUTS, Layout::Petals), 1);
        assert_eq!(choice_index(&PATH_FORMATS, PathFormat::ShellQuoted), 1);
    }

    #[test]
    fn terminal_menu_falls_back_to_the_first_item() {
        let terminals: Vec<TerminalApp> = ["com.apple.Terminal", "com.mitchellh.ghostty"]
            .into_iter()
            .map(|id| TerminalApp {
                id: id.into(),
                name: id.into(),
            })
            .collect();
        assert_eq!(terminal_index(&terminals, Some("com.mitchellh.ghostty")), 1);
        assert_eq!(terminal_index(&terminals, None), 0);
        assert_eq!(terminal_index(&terminals, Some("dev.warp.Warp-Stable")), 0);
        assert_eq!(terminal_index(&[], None), 0);
    }

    #[test]
    fn hiding_the_last_shown_action_changes_nothing() {
        use vento_core::actions::ActionId;
        let mut s = Settings {
            actions: vec![ActionId::Move],
            ..Settings::default()
        };
        let before = s.clone();
        assert!(show_action(&mut s, 0, false), "not the wheel being full");
        assert_eq!(s, before);
        // Out of range: nothing either.
        assert!(show_action(&mut s, 99, true));
        assert_eq!(s, before);
        // Showing another one keeps its row's place.
        let copy_to = s
            .action_rows()
            .iter()
            .position(|(a, _)| *a == ActionId::CopyTo)
            .unwrap();
        show_action(&mut s, copy_to, true);
        assert_eq!(s.actions, [ActionId::Move, ActionId::CopyTo]);
        assert!(!s.hidden_actions.contains(&ActionId::CopyTo));
        show_action(&mut s, 0, false);
        assert_eq!(s.actions, [ActionId::CopyTo]);
    }

    #[test]
    fn a_full_wheel_refuses_another_action() {
        use vento_core::actions::ActionId;
        // Twelve shown, Markup the thirteenth, last in the list.
        let mut s = Settings::default();
        let rows: Vec<_> = ActionId::ALL
            .iter()
            .map(|&a| (a, a != ActionId::Markup))
            .collect();
        assert!(s.set_action_rows(&rows));
        let before = s.clone();
        let markup = s
            .action_rows()
            .iter()
            .position(|(a, _)| *a == ActionId::Markup)
            .unwrap();
        assert!(!show_action(&mut s, markup, true), "refused: full");
        assert_eq!(s, before, "a refused switch-on changes nothing");
        // Switching one off makes room, and the same switch then works.
        assert!(show_action(&mut s, 0, false));
        assert_eq!(s.actions.len(), MAX_ACTIONS - 1);
        let markup = s
            .action_rows()
            .iter()
            .position(|(a, _)| *a == ActionId::Markup)
            .unwrap();
        assert!(show_action(&mut s, markup, true));
        assert!(s.actions.contains(&ActionId::Markup));
        assert_eq!(s.actions.len(), MAX_ACTIONS);
        // Turning an action that is already on, on again, is not a refusal.
        assert!(show_action(&mut s, 1, true));
    }

    #[test]
    fn moving_an_action_reorders_the_wheel() {
        use vento_core::actions::ActionId;
        let mut s = Settings::default();
        // Terminal (row 4) to the top.
        move_action(&mut s, 4, 0);
        assert_eq!(
            s.actions,
            [
                ActionId::Terminal,
                ActionId::Pocket,
                ActionId::Copy,
                ActionId::Move,
                ActionId::CopyPath,
            ]
        );
        // A hidden row dragged among the shown ones stays hidden and the
        // list keeps the shown rows first: it lands first of the hidden.
        // Pdf and Share are listed only where they are available; Rename
        // always is, then Markup.
        let hidden = |head: &[ActionId]| {
            let mut v = head.to_vec();
            if ActionId::Pdf.available() {
                v.push(ActionId::Pdf);
            }
            if ActionId::Share.available() {
                v.push(ActionId::Share);
            }
            v.push(ActionId::Rename);
            v.push(ActionId::Markup);
            v
        };
        show_action(&mut s, 1, false);
        assert_eq!(
            s.hidden_actions,
            hidden(&[
                ActionId::Pocket,
                ActionId::CopyTo,
                ActionId::Archive,
                ActionId::Info,
                ActionId::Convert,
            ])
        );
        move_action(&mut s, 5, 1);
        assert_eq!(
            s.hidden_actions,
            hidden(&[
                ActionId::CopyTo,
                ActionId::Pocket,
                ActionId::Archive,
                ActionId::Info,
                ActionId::Convert,
            ])
        );
        assert_eq!(s.actions.len(), 4);
        let before = s.clone();
        move_action(&mut s, 99, 0);
        assert_eq!(s, before);
    }

    #[test]
    fn pinning_refuses_a_duplicate_and_stops_at_seven() {
        let mut s = Settings::default();
        pin_folder(&mut s, Path::new("/a"));
        pin_folder(&mut s, Path::new("/a"));
        assert_eq!(s.pinned_folders, [PathBuf::from("/a")]);
        for i in 1..10 {
            pin_folder(&mut s, &PathBuf::from(format!("/f{i}")));
        }
        assert_eq!(s.pinned_folders.len(), MAX_PINNED);
        assert_eq!(s.pinned_folders.last(), Some(&PathBuf::from("/f6")));
        unpin_folder(&mut s, 0);
        assert_eq!(s.pinned_folders.first(), Some(&PathBuf::from("/f1")));
        let before = s.clone();
        unpin_folder(&mut s, 9);
        assert_eq!(s, before);
    }

    #[test]
    fn keep_awake_times_are_added_in_place_once_and_up_to_six() {
        let mut s = Settings {
            keep_awake_times: vec![15, 60],
            ..Settings::default()
        };
        add_awake_time(&mut s, 45);
        assert_eq!(s.keep_awake_times, [15, 45, 60]);
        assert!(!can_add_awake_time(&s, 45));
        add_awake_time(&mut s, 45);
        assert_eq!(s.keep_awake_times, [15, 45, 60]);
        for m in [90, 180, 300] {
            add_awake_time(&mut s, m);
        }
        assert_eq!(s.keep_awake_times.len(), MAX_TIMES);
        assert!(!can_add_awake_time(&s, 600));
        add_awake_time(&mut s, 600);
        assert_eq!(s.keep_awake_times, [15, 45, 60, 90, 180, 300]);
    }

    #[test]
    fn taking_off_the_time_the_tile_starts_makes_it_start_until_stopped() {
        let mut s = Settings::default();
        choose_awake_start(&mut s, 3);
        assert_eq!(s.keep_awake_start, 60);
        assert_eq!(awake_start_index(&s), 3);
        remove_awake_time(&mut s, 0);
        assert_eq!(s.keep_awake_times, [30, 60, 120, 240, 480]);
        assert_eq!(s.keep_awake_start, 60);
        assert_eq!(awake_start_index(&s), 2);
        remove_awake_time(&mut s, 1);
        assert_eq!(s.keep_awake_start, 0);
        assert_eq!(awake_start_index(&s), 0);
        // Out of range does nothing.
        remove_awake_time(&mut s, 9);
        choose_awake_start(&mut s, 9);
        choose_awake_start(&mut s, -1);
        assert_eq!(s.keep_awake_times, [30, 120, 240, 480]);
        assert_eq!(s.keep_awake_start, 0);
    }

    #[test]
    fn the_usual_times_come_back_and_keep_a_start_among_them() {
        let mut s = Settings {
            keep_awake_times: vec![45, 120],
            keep_awake_start: 120,
            ..Settings::default()
        };
        restore_awake_times(&mut s);
        assert_eq!(s.keep_awake_times, DEFAULT_TIMES);
        assert_eq!(s.keep_awake_start, 120);
        s.keep_awake_times = vec![45];
        s.keep_awake_start = 45;
        restore_awake_times(&mut s);
        assert_eq!(s.keep_awake_start, 0);
    }

    #[test]
    fn hold_steps_by_100_within_200_to_1000() {
        let mut s = Settings::default();
        step_hold(&mut s, 1);
        assert_eq!(s.move_hold_ms, 500);
        step_hold(&mut s, -1);
        step_hold(&mut s, -1);
        assert_eq!(s.move_hold_ms, 300);
        step_hold(&mut s, -5);
        assert_eq!(s.move_hold_ms, MIN_MOVE_HOLD_MS);
        step_hold(&mut s, 20);
        assert_eq!(s.move_hold_ms, MAX_MOVE_HOLD_MS);
    }

    /// A screen with no notch, no top bar room and no taskbar corner.
    fn plain_home() -> IslandHome {
        IslandHome {
            screen: Rect {
                x: 0.0,
                y: 0.0,
                w: 1280.0,
                h: 800.0,
            },
            notch: None,
            menu_bar_h: 24.0,
            slot: None,
            tray_corner: None,
        }
    }

    #[test]
    fn screens_row_only_with_a_notch() {
        let notch = IslandHome {
            notch: Some(Rect {
                x: 560.0,
                y: 0.0,
                w: 160.0,
                h: 24.0,
            }),
            ..plain_home()
        };
        assert!(screens_row_shown(true, &[plain_home(), notch]));
        assert!(!screens_row_shown(true, &[plain_home()]));
        assert!(!screens_row_shown(true, &[]));
        // Never off a Mac, whatever the screens have.
        assert!(!screens_row_shown(false, &[notch]));
    }

    #[test]
    fn place_row_follows_the_screen_the_island_is_on() {
        let primary = plain_home();
        let second = IslandHome {
            screen: Rect {
                x: 1280.0,
                ..primary.screen
            },
            ..primary
        };
        let screens = IslandScreens {
            homes: vec![primary, second],
            primary: Some(primary),
            supported: true,
        };
        let mut s = Settings {
            island_mode: IslandMode::Virtual,
            island_screen: Some("1280x800+1280+0".to_owned()),
            ..Settings::default()
        };
        assert_eq!(screens.key(&s).as_deref(), Some("1280x800+1280+0"));
        // The screen in the settings is gone: the island is on the primary,
        // and the row sets the primary's place; the gone screen's is kept.
        s.island_screen = Some("1920x1080+2560+0".to_owned());
        s.island_places.insert(
            "1920x1080+2560+0".to_owned(),
            ScreenPlace {
                place: IslandPlace::Right,
                free: None,
            },
        );
        let key = screens.key(&s);
        assert_eq!(key.as_deref(), Some("1280x800+0+0"));
        s.set_island_spot(key.as_deref(), IslandSpot::Side(IslandPlace::Left));
        assert_eq!(
            s.island_spot(Some("1280x800+0+0")),
            IslandSpot::Side(IslandPlace::Left)
        );
        assert_eq!(
            s.island_spot(Some("1920x1080+2560+0")),
            IslandSpot::Side(IslandPlace::Right)
        );
        // Where the virtual island is not offered, the primary's.
        let unsupported = IslandScreens {
            supported: false,
            ..screens
        };
        s.island_screen = Some("1280x800+1280+0".to_owned());
        assert_eq!(unsupported.key(&s).as_deref(), Some("1280x800+0+0"));
    }

    #[test]
    fn top_bar_room_is_notch_style_where_the_virtual_island_is_offered() {
        // GNOME with the extension: the virtual island is offered,
        // and the other island in the top bar room is notch-style, so the
        // page shows its jobs and shimmer rows under the Island menu.
        let slot = IslandHome {
            slot: Some(Rect {
                x: 560.0,
                y: 0.0,
                w: 160.0,
                h: 24.0,
            }),
            ..plain_home()
        };
        assert!(virtual_offered(&slot, true));
        assert!(notch_style_home(&slot));
        let notch = IslandHome {
            notch: Some(Rect {
                x: 560.0,
                y: 0.0,
                w: 160.0,
                h: 24.0,
            }),
            ..plain_home()
        };
        assert!(notch_style_home(&notch));
        assert!(!notch_style_home(&plain_home()));
    }

    #[test]
    fn classic_label_names_todays_place() {
        let windows = IslandHome {
            tray_corner: Some(TrayCorner {
                work: Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 1280.0,
                    h: 752.0,
                },
                left: false,
            }),
            ..plain_home()
        };
        assert_eq!(classic_label(&windows, false), "By the clock");
        assert_eq!(classic_label(&plain_home(), true), "In the top bar");
        assert_eq!(classic_label(&plain_home(), false), "Plain pill");
    }

    #[test]
    fn glass_presets_and_slider_store_stepped_values() {
        let mut s = Settings::default();
        apply_glass(&mut s, 58);
        assert_eq!(s.island_glass, 60);
        apply_glass(&mut s, 3);
        assert_eq!(s.island_glass, 10);
    }

    #[test]
    fn step_card_secs_stays_in_range() {
        let mut s = Settings::default();
        assert_eq!(s.screenshot_card_secs, 4);
        step_card_secs(&mut s, -5);
        assert_eq!(s.screenshot_card_secs, 2);
        step_card_secs(&mut s, 1);
        assert_eq!(s.screenshot_card_secs, 3);
        step_card_secs(&mut s, 9);
        assert_eq!(s.screenshot_card_secs, 8);
    }

    #[test]
    fn card_time_reads_in_both_languages() {
        assert_eq!(card_secs_text(4), "4 s");
        vento_core::i18n::with_language("ar", || assert_eq!(card_secs_text(4), "\u{200f}4 ث"));
    }

    #[test]
    fn recorder_reads_the_key_by_its_place_with_the_modifiers_held() {
        let ctrl_alt = ModifiersState::CONTROL | ModifiersState::ALT;
        let key = |code| PhysicalKey::Code(code);
        assert_eq!(
            key_press(ctrl_alt, key(KeyCode::KeyK)),
            KeyPress::Combo("ctrl+alt+k".into())
        );
        let all = ctrl_alt | ModifiersState::SHIFT | ModifiersState::SUPER;
        assert_eq!(
            key_press(all, key(KeyCode::Digit7)),
            KeyPress::Combo("ctrl+alt+shift+cmd+7".into())
        );
        assert_eq!(
            key_press(ModifiersState::SUPER, key(KeyCode::KeyQ)),
            KeyPress::Combo("cmd+q".into())
        );
        assert_eq!(key_press(ctrl_alt, key(KeyCode::Escape)), KeyPress::Cancel);
        assert_eq!(
            key_press(ModifiersState::CONTROL, key(KeyCode::AltLeft)),
            KeyPress::Modifier
        );
        // Keys a shortcut cannot use give a spec that does not parse.
        let KeyPress::Combo(f1) = key_press(ctrl_alt, key(KeyCode::F1)) else {
            panic!("F1 is a combination");
        };
        assert!(parse_shortcut(&f1).is_none());
        let KeyPress::Combo(bare) = key_press(ModifiersState::empty(), key(KeyCode::KeyP)) else {
            panic!("P is a combination");
        };
        assert!(parse_shortcut(&bare).is_none());
    }

    #[test]
    fn refused_shortcuts_say_why() {
        let defaults = Settings::default();
        let refusal = |spec| shortcut_refusal(spec, ShortcutFor::Pocket, &defaults);
        assert_eq!(refusal("ctrl+alt+k"), None);
        assert_eq!(refusal("p"), Some(NOT_A_SHORTCUT));
        assert_eq!(refusal("ctrl+alt+?"), Some(NOT_A_SHORTCUT));
        assert_eq!(refusal("shift+k"), Some(NOT_A_SHORTCUT));
        // macOS's own shortcuts are only refused on a Mac.
        let reserved = cfg!(target_os = "macos").then_some(RESERVED_SHORTCUT);
        assert_eq!(refusal("cmd+q"), reserved);
        assert_eq!(refusal("cmd+h"), reserved);
        assert_eq!(refusal("cmd+shift+4"), reserved);
        assert_eq!(
            refusal("ctrl+alt+v"),
            Some("The Clipboard uses this shortcut")
        );
    }

    #[test]
    fn screen_text_refuses_the_clipboard_and_pocket_keys() {
        let defaults = Settings::default();
        assert_eq!(
            shortcut_refusal("ctrl+alt+v", ShortcutFor::ScreenText, &defaults),
            Some("The Clipboard uses this shortcut")
        );
        assert_eq!(
            shortcut_refusal("ctrl+alt+p", ShortcutFor::ScreenText, &defaults),
            Some("The Pocket uses this shortcut")
        );
        assert_eq!(
            shortcut_refusal(
                &defaults.screen_text_shortcut,
                ShortcutFor::Pocket,
                &defaults
            ),
            Some("Copy from screen uses this shortcut")
        );
        assert_eq!(
            shortcut_refusal("ctrl+alt+e", ShortcutFor::ScreenText, &defaults),
            None
        );
    }

    /// Settings with these Pocket and Clipboard shortcuts.
    fn saved(pocket: &str, clipboard: &str) -> Settings {
        Settings {
            pocket_shortcut: pocket.to_owned(),
            clipboard_shortcut: clipboard.to_owned(),
            ..Settings::default()
        }
    }

    /// Runs [`apply_shortcut`] for `target` over the settings `saved`, with
    /// a register that fails for the specs in `unregistrable` and a save
    /// that fails when `save_fails`, and returns the outcome, every call
    /// made, in order, and the settings as the save left them.
    fn apply_with_fakes(
        target: ShortcutFor,
        spec: &str,
        saved: &Settings,
        unregistrable: &[&str],
        save_fails: bool,
    ) -> (ShortcutOutcome, Vec<String>, Settings) {
        let calls = RefCell::new(Vec::new());
        let after = RefCell::new(saved.clone());
        let register = |which: ShortcutFor, s: &str| {
            calls.borrow_mut().push(format!("register {which:?} {s}"));
            if unregistrable.contains(&s) {
                Err("already taken".to_owned())
            } else {
                Ok(())
            }
        };
        let save = |change: &dyn Fn(&mut Settings)| {
            change(&mut after.borrow_mut());
            calls.borrow_mut().push("save".to_owned());
            if save_fails {
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            } else {
                Ok(())
            }
        };
        let outcome = apply_shortcut(target, spec, saved, &register, save);
        (outcome, calls.into_inner(), after.into_inner())
    }

    #[test]
    fn a_shortcut_is_saved_only_after_it_registered() {
        let defaults = saved("ctrl+alt+p", "ctrl+alt+v");
        let (outcome, calls, after) =
            apply_with_fakes(ShortcutFor::Pocket, "ctrl+alt+k", &defaults, &[], false);
        assert!(matches!(outcome, ShortcutOutcome::Applied));
        assert_eq!(calls, ["register Pocket ctrl+alt+k", "save"]);
        assert_eq!(after.pocket_shortcut, "ctrl+alt+k");
        // The one saved already: registered (a no-op for the real one), not
        // saved again.
        let (outcome, calls, _) =
            apply_with_fakes(ShortcutFor::Pocket, "ctrl+alt+p", &defaults, &[], false);
        assert!(matches!(outcome, ShortcutOutcome::Applied));
        assert_eq!(calls, ["register Pocket ctrl+alt+p"]);
    }

    #[test]
    fn clipboard_shortcut_is_saved_to_its_key() {
        let defaults = saved("ctrl+alt+p", "ctrl+alt+v");
        let (outcome, calls, after) =
            apply_with_fakes(ShortcutFor::Clipboard, "ctrl+alt+c", &defaults, &[], false);
        assert!(matches!(outcome, ShortcutOutcome::Applied));
        assert_eq!(calls, ["register Clipboard ctrl+alt+c", "save"]);
        assert_eq!(after.clipboard_shortcut, "ctrl+alt+c");
        assert_eq!(after.pocket_shortcut, "ctrl+alt+p");
        // One that cannot register brings the Clipboard's old one back.
        let (outcome, calls, _) = apply_with_fakes(
            ShortcutFor::Clipboard,
            "ctrl+alt+c",
            &defaults,
            &["ctrl+alt+c"],
            false,
        );
        assert!(matches!(
            outcome,
            ShortcutOutcome::Refused(UNUSABLE_SHORTCUT)
        ));
        assert_eq!(
            calls,
            [
                "register Clipboard ctrl+alt+c",
                "register Clipboard ctrl+alt+v"
            ]
        );
    }

    #[test]
    fn same_shortcut_as_the_other_is_refused() {
        let defaults = saved("ctrl+alt+p", "ctrl+alt+v");
        let (outcome, calls, _) =
            apply_with_fakes(ShortcutFor::Clipboard, "ctrl+alt+p", &defaults, &[], false);
        assert!(matches!(
            outcome,
            ShortcutOutcome::Refused("The Pocket uses this shortcut")
        ));
        assert!(calls.is_empty());
        let (outcome, calls, _) =
            apply_with_fakes(ShortcutFor::Pocket, "ctrl+alt+v", &defaults, &[], false);
        assert!(matches!(
            outcome,
            ShortcutOutcome::Refused("The Clipboard uses this shortcut")
        ));
        assert!(calls.is_empty());
        // The same keys written another way are the same shortcut.
        let (outcome, _, _) = apply_with_fakes(
            ShortcutFor::Pocket,
            "ctrl+alt+v",
            &saved("ctrl+alt+p", "alt+ctrl+v"),
            &[],
            false,
        );
        assert!(matches!(
            outcome,
            ShortcutOutcome::Refused("The Clipboard uses this shortcut")
        ));
    }

    #[test]
    fn a_refused_shortcut_is_never_tried() {
        let defaults = saved("ctrl+alt+p", "ctrl+alt+v");
        #[cfg(target_os = "macos")]
        {
            let (outcome, calls, _) =
                apply_with_fakes(ShortcutFor::Pocket, "cmd+q", &defaults, &[], false);
            assert!(matches!(
                outcome,
                ShortcutOutcome::Refused(RESERVED_SHORTCUT)
            ));
            assert!(calls.is_empty());
        }
        let (outcome, calls, _) =
            apply_with_fakes(ShortcutFor::Pocket, "shift+k", &defaults, &[], false);
        assert!(matches!(outcome, ShortcutOutcome::Refused(NOT_A_SHORTCUT)));
        assert!(calls.is_empty());
        let (outcome, calls, _) =
            apply_with_fakes(ShortcutFor::Pocket, "ctrl+alt+?", &defaults, &[], false);
        assert!(matches!(outcome, ShortcutOutcome::Refused(NOT_A_SHORTCUT)));
        assert!(calls.is_empty());
    }

    #[test]
    fn a_shortcut_that_cannot_register_brings_the_old_one_back_unsaved() {
        let (outcome, calls, _) = apply_with_fakes(
            ShortcutFor::Pocket,
            "ctrl+alt+k",
            &saved("ctrl+alt+p", "ctrl+alt+v"),
            &["ctrl+alt+k"],
            false,
        );
        assert!(matches!(
            outcome,
            ShortcutOutcome::Refused(UNUSABLE_SHORTCUT)
        ));
        assert_eq!(
            calls,
            ["register Pocket ctrl+alt+k", "register Pocket ctrl+alt+p"]
        );
    }

    #[test]
    fn a_failed_save_brings_the_old_shortcut_back() {
        let (outcome, calls, _) = apply_with_fakes(
            ShortcutFor::Pocket,
            "ctrl+alt+k",
            &saved("ctrl+alt+p", "ctrl+alt+v"),
            &[],
            true,
        );
        assert!(matches!(outcome, ShortcutOutcome::NotSaved(_)));
        assert_eq!(
            calls,
            [
                "register Pocket ctrl+alt+k",
                "save",
                "register Pocket ctrl+alt+p"
            ]
        );
    }

    #[test]
    fn save_error_is_worded_for_the_notice() {
        let e = io::Error::from(io::ErrorKind::PermissionDenied);
        assert_eq!(
            save_error_text(&e),
            "Couldn't save settings: permission denied"
        );
        // Without wording of its own, a kind shows the text of the error.
        let other = io::Error::other("wrong format");
        assert_eq!(
            save_error_text(&other),
            "Couldn't save settings: wrong format"
        );
    }

    fn parse_error(line: Option<usize>, message: &str) -> SettingsError {
        SettingsError::Parse {
            line,
            message: message.into(),
        }
    }

    fn read_error(kind: io::ErrorKind) -> SettingsError {
        SettingsError::Read(io::Error::from(kind))
    }

    #[test]
    fn notice_names_the_error() {
        assert_eq!(
            notice_text(&parse_error(Some(3), "expected =")),
            "Your settings file has an error on line 3: expected =; changing a setting here will replace it"
        );
        assert_eq!(
            notice_text(&parse_error(None, "unexpected end")),
            "Your settings file can't be read (unexpected end); changing a setting here will replace it"
        );
        assert_eq!(
            notice_text(&read_error(io::ErrorKind::PermissionDenied)),
            "Your settings file can't be read (permission denied); changing a setting here will replace it"
        );
    }

    #[test]
    fn a_notice_is_worded_when_it_is_shown() {
        // The error is kept as it happened and worded at each showing, so the
        // same error follows the language.
        let error = read_error(io::ErrorKind::PermissionDenied);
        let english = notice_text(&error);
        let arabic = vento_core::i18n::with_language("ar", || notice_text(&error));
        assert_ne!(english, arabic);
        assert_eq!(notice_text(&error), english);
    }

    #[test]
    fn notices_and_refusals_read_in_arabic() {
        vento_core::i18n::with_language("ar", || {
            assert_eq!(
                notice_text(&parse_error(Some(3), "expected =")),
                "في ملف الإعدادات خطأ في السطر 3: expected =؛ تغيير أي إعداد هنا سيستبدله"
            );
            assert_eq!(
                notice_text(&read_error(io::ErrorKind::PermissionDenied)),
                "تعذّرت قراءة ملف الإعدادات (لا توجد صلاحية)؛ تغيير أي إعداد هنا سيستبدله"
            );
            let e = io::Error::from(io::ErrorKind::PermissionDenied);
            assert_eq!(save_error_text(&e), "تعذّر حفظ الإعدادات: لا توجد صلاحية");
            assert_eq!(hold_text(400), "400 م.ث");
            assert_eq!(
                refusal_text(NOT_A_SHORTCUT),
                "استخدم مفتاح تعديل مع حرف أو رقم"
            );
        });
        assert_eq!(hold_text(400), "400 ms");
    }

    #[test]
    fn every_refusal_has_a_translation() {
        let refusals = [
            NOT_A_SHORTCUT,
            RESERVED_SHORTCUT,
            UNUSABLE_SHORTCUT,
            ShortcutFor::Pocket.in_use(),
            ShortcutFor::Clipboard.in_use(),
            ShortcutFor::ScreenText.in_use(),
        ];
        for reason in refusals {
            assert_eq!(refusal_text(reason), reason, "English is the text itself");
            vento_core::i18n::with_language("ar", || {
                assert_ne!(refusal_text(reason), reason, "{reason} has no Arabic");
            });
        }
    }

    #[test]
    fn page_names_read_in_arabic_and_the_move_page_differs_from_the_action() {
        vento_core::i18n::with_language("ar", || {
            let names: Vec<_> = pages(true).into_iter().map(Page::label).collect();
            assert_eq!(
                names,
                [
                    "عام",
                    "العجلة",
                    "النقل",
                    "الجيب",
                    "الجزيرة",
                    "الحافظة",
                    "النسخ من الشاشة",
                    "لقطات الشاشة",
                    // No tanween: a bold title's line box cuts the mark off.
                    "إبقاء الجهاز مستيقظا",
                    "حول"
                ]
            );
            assert_ne!(
                Page::Move.label(),
                vento_core::actions::ActionId::Move.label()
            );
        });
        assert_eq!(Page::Move.label(), "Move");
        assert_eq!(Page::CopyFromScreen.label(), "Copy from screen");
    }

    #[test]
    fn copy_from_screen_has_a_page_only_where_supported() {
        use Page::*;
        assert_eq!(
            pages(true),
            vec![
                General,
                Wheel,
                Move,
                Pocket,
                Island,
                Clipboard,
                CopyFromScreen,
                Screenshots,
                KeepAwake,
                About
            ]
        );
        assert!(!pages(false).contains(&CopyFromScreen));
        assert!(pages(false).contains(&Screenshots));
        assert_eq!(pages(false).len(), 9);
    }

    #[test]
    fn closing_a_how_to_card_saves_its_page_once_and_opening_forgets_it() {
        let mut s = Settings::default();
        set_how_to_open(&mut s, Page::Pocket, false);
        set_how_to_open(&mut s, Page::Pocket, false);
        set_how_to_open(&mut s, Page::CopyFromScreen, false);
        assert_eq!(s.closed_how_to, ["pocket", "copy_from_screen"]);
        set_how_to_open(&mut s, Page::Pocket, true);
        assert_eq!(s.closed_how_to, ["copy_from_screen"]);
    }

    #[test]
    fn pages_have_ids_in_the_order_of_the_enum() {
        use Page::*;
        let all = pages(true);
        let ids: Vec<i32> = all.iter().map(|p| p.id()).collect();
        assert_eq!(ids, (0..10).collect::<Vec<_>>());
        assert_eq!(General.id(), 0);
        assert_eq!(Island.id(), 4);
        assert_eq!(CopyFromScreen.id(), 6);
        assert_eq!(Screenshots.id(), 7);
        assert_eq!(About.id(), 9);
        // A page left out does not shift the ids of the others.
        let ids: Vec<i32> = pages(false).iter().map(|p| p.id()).collect();
        assert_eq!(ids, vec![0, 1, 2, 3, 4, 5, 7, 8, 9]);
    }

    #[test]
    fn appearance_choices_map_both_ways() {
        assert_eq!(choice(&APPEARANCES, 2), Some(Appearance::Dark));
        assert_eq!(choice_index(&APPEARANCES, Appearance::Light), 1);
    }

    #[test]
    fn recording_stops_when_the_window_closes() {
        let calls = RefCell::new(Vec::new());
        let close = |recording| {
            calls.borrow_mut().clear();
            close_with(
                recording,
                || calls.borrow_mut().push("stop recording"),
                || calls.borrow_mut().push("restore menu"),
                || calls.borrow_mut().push("hide"),
            );
            calls.borrow().clone()
        };
        assert_eq!(close(true), ["stop recording", "restore menu", "hide"]);
        // Not recording: nothing to stop, but the menu bar comes back all
        // the same.
        assert_eq!(close(false), ["restore menu", "hide"]);
    }

    #[test]
    fn a_click_or_the_keyboard_turns_the_user_to_the_window() {
        use slint::winit_030::winit::event::{DeviceId, MouseButton};
        let click = |state| WindowEvent::MouseInput {
            device_id: DeviceId::dummy(),
            state,
            button: MouseButton::Left,
        };
        assert_eq!(turn(&click(ElementState::Pressed)), Turn::Now);
        assert_eq!(turn(&click(ElementState::Released)), Turn::No);
        assert_eq!(turn(&WindowEvent::Focused(true)), Turn::IfStillKey);
        assert_eq!(turn(&WindowEvent::Focused(false)), Turn::No);
    }

    #[test]
    fn closing_leaves_the_focus_with_another_vento_window() {
        assert!(hands_focus_back(false, false));
        // Open again by then, or the Quick panel or Info is open.
        assert!(!hands_focus_back(true, false));
        assert!(!hands_focus_back(false, true));
    }

    #[test]
    fn a_new_window_opens_centred_on_the_screen() {
        let screen = Rect {
            x: 1440.0,
            y: 25.0,
            w: 1920.0,
            h: 1055.0,
        };
        assert_eq!(centred_on(&screen, 680.0, 520.0), (2060.0, 292.5));
        // Larger than the screen: from its top-left corner.
        let small = Rect {
            x: 0.0,
            y: 25.0,
            w: 600.0,
            h: 400.0,
        };
        assert_eq!(centred_on(&small, 680.0, 520.0), (0.0, 25.0));
    }

    fn running() -> Version {
        Version::parse("0.3.0").unwrap()
    }

    /// Unix seconds of 2026-11-05 at the given time, UTC.
    fn utc(hour: i8, minute: i8) -> i64 {
        jiff::civil::date(2026, 11, 5)
            .at(hour, minute, 0, 0)
            .to_zoned(TimeZone::UTC)
            .unwrap()
            .timestamp()
            .as_second()
    }

    fn view_at(state: &UpdateState, now: i64) -> AboutUpdateView {
        about_update_view_in(state, running(), now, &TimeZone::UTC)
    }

    #[test]
    fn up_to_date_says_when_it_last_checked_today() {
        let state = UpdateState::UpToDate {
            checked_at: Some(utc(10, 42)),
        };
        let view = view_at(&state, utc(15, 0));
        assert_eq!(view.kind, 0);
        assert_eq!(view.title, "You're up to date");
        assert_eq!(view.detail, "Checked today at 10:42");
    }

    #[test]
    fn an_earlier_day_reads_as_a_date() {
        let state = UpdateState::UpToDate {
            checked_at: Some(utc(23, 59) - 2 * 86_400),
        };
        let view = view_at(&state, utc(0, 5));
        assert_eq!(view.detail, "Checked 3 Nov");
    }

    #[test]
    fn up_to_date_with_no_check_yet_has_no_detail() {
        let view = view_at(&UpdateState::UpToDate { checked_at: None }, utc(15, 0));
        assert_eq!(view.kind, 0);
        assert_eq!(view.detail, "");
    }

    #[test]
    fn checked_today_reads_in_arabic() {
        let state = UpdateState::UpToDate {
            checked_at: Some(utc(10, 42)),
        };
        with_language("ar", || {
            let view = view_at(&state, utc(15, 0));
            assert!(view.detail.contains("10:42"), "{}", view.detail);
            assert!(!view.detail.contains("Checked"), "{}", view.detail);
        });
    }

    #[test]
    fn the_system_zone_view_agrees_with_the_clock() {
        let now = utc(15, 0);
        let state = UpdateState::UpToDate {
            checked_at: Some(now),
        };
        let view = about_update_view(&state, running(), now);
        assert!(
            view.detail.starts_with("Checked today at "),
            "{}",
            view.detail
        );
    }

    #[test]
    fn a_failed_check_is_kind_6_with_its_reason() {
        let state = UpdateState::CheckFailed {
            reason: "No connection".into(),
        };
        let view = view_at(&state, utc(15, 0));
        assert_eq!(view.kind, 6);
        assert_eq!(view.title, "Couldn't check for updates");
        assert_eq!(view.detail, "No connection");
    }

    #[test]
    fn a_check_under_way_is_kind_7() {
        let view = view_at(&UpdateState::Checking, utc(15, 0));
        assert_eq!(view.kind, 7);
        assert_eq!(view.title, "Checking for updates\u{2026}");
    }

    #[test]
    fn the_other_states_read_as_the_panel_does() {
        // A failure the watcher recorded: no update known, yet Try again.
        let state = UpdateState::Failed {
            update: None,
            version: Version::parse("0.4.0").unwrap(),
            reason: "Vento didn't quit".into(),
        };
        let view = view_at(&state, utc(15, 0));
        assert_eq!(view, crate::panel::update_view(&state, running()));
        assert_eq!(view.kind, 5);
        assert!(view.can_retry);
    }
}
